"""Fit a small temporal Lead network from the actual iPhone feature extractor.

The Swift bridge sees only pixels, the address and the clock. Supervision is
attached to those returned components separately. Network outputs are image
observations. The native flight fit remains the sole source of launch values.
"""

import argparse
import hashlib
import json
import re
from datetime import datetime
from pathlib import Path
from zoneinfo import ZoneInfo

import numpy as np

from . import model_source, omni_eval
from .flight_optics import MID, REST, project
from .flight_study import digest, write
from .lead_rtx import FACE_HASH
from .lead_video import luma
from .measurement_splits import check
from .native_detector import bridge
from .omni_eval import require_receipt

SCHEMA = model_source.LEAD
SOURCE = "dimple-lead-ultrawide-v1"
TICKS = np.arange(-12, 25)
N_FEATURES = 103
SPLITS = ("train", "train", "dev", "test")
BAG = omni_eval.SWEEP_PLAN
# The seed partitions belong to the same motion registry used by the renderer.
RAISED_BAG, HIGH_BAG, DRIVER_BAG = (
    next(k for k, start in omni_eval.BAG_OFFSETS.items() if start == offset)
    for offset in (10000, 20000, 30000)
)


def split(clip):
    family = clip["id"]
    if not re.fullmatch(r"s[0-9]+_[0-3]", family):
        raise ValueError("Invalid source motion ID")
    expected = SPLITS[int(family[-1])]
    if clip.get("split", expected) != expected:
        raise ValueError("Source motion crossed splits")
    return expected


def inventory(root, home=False):
    """Check families before feature extraction, including all repeated renders."""
    clips = []
    rows = []
    manifest = hashlib.sha256()
    plans = set()
    for path in sorted(root.rglob("manifest.json")):
        batch = json.loads(path.read_bytes())
        if batch.get("schema") != SOURCE:
            raise ValueError("Unexpected Lead capture source in training root")
        require_receipt(batch.get("scene"))
        if (
            batch["probe"]
            or batch["renderer"] != "PathTracing"
            or batch["face_sha256"] != FACE_HASH
            or batch["expansion_sha256"] not in (BAG, RAISED_BAG, HIGH_BAG, DRIVER_BAG)
        ):
            raise ValueError(
                "Expected checked full-scene Lead renders and club landmarks"
            )
        # The sofa can hide the projected club and ball in Home. No Home
        # labels enter fitting or model selection, even for an unfiltered root.
        venues = {c["venue"] for c in batch["clips"]}
        if len(venues) != 1 or not venues.issubset({"Home", "Bay", "Range", "Fairway"}):
            raise ValueError("A render batch must have one known venue")
        if ("Home" in venues) != home:
            continue
        plans.add(batch["expansion_sha256"])
        manifest.update(json.dumps(batch, sort_keys=True, allow_nan=False).encode())
        if batch["clock_hz"] != 240 or not batch["clips"]:
            raise ValueError("Wrong frame clock or empty render batch")
        for clip in batch["clips"]:
            name = clip["file"]
            if (
                clip["view"] != "lead"
                or Path(name).name != name
                or not name.endswith((".npz", ".mp4"))
                or not np.array_equal(TICKS, clip["ticks"])
            ):
                raise ValueError("Expected an unmarked 240 Hz Lead burst")
            token = f"{clip['id']}-{clip['venue']}-{clip['seed']}"
            rows.append(
                dict(
                    event_id=token,
                    family_id=clip["id"],
                    dataset=SOURCE,
                    version="1",
                    modality="rendered",
                    seed=clip["seed"],
                    split=split(clip),
                    view="lead",
                    asset_sha256=clip["sha256"],
                )
            )
            clips.append((token, path.parent / name, clip))
    audit = check(rows, require_hashes=True)
    audit["plans"] = sorted(plans)
    audit["render_sha256"] = manifest.hexdigest()
    return clips, rows, audit


def read(path, clip):
    if path.is_symlink() or digest(path) != clip["sha256"]:
        raise ValueError(f"Changed input: {path.name}")
    frames = luma(path)
    if (
        path.suffix == ".mp4"
        and hashlib.sha256(frames).hexdigest() != clip["decoded_luma_sha256"]
    ):
        raise ValueError("Decoded luma differs from the render worker")
    return frames


def address(clip):
    """Project a known stationary mount, without using any flight labels."""
    cam = clip["camera"]
    if (
        (cam["width"], cam["height"]) != (960, 540)
        or not np.allclose([cam.get("cx", MID[0]), cam.get("cy", MID[1])], MID)
        or not 300 <= cam["focal"] <= 430
        or not 0 <= clip["tee_m"] <= 0.102
        or not abs(clip["readout_s"]) <= 1 / 240
    ):
        raise ValueError("Invalid Ultra Wide mount")
    return REST + [0, 0, clip["tee_m"]]


def targets(clip):
    """Return valid row-time targets and masks, excluding mixed exposures."""
    ball = np.asarray(clip["ball_px"], dtype=float)
    club = np.asarray(clip["club_px"], dtype=float)
    if (
        ball.shape != (len(TICKS), 3)
        or club.shape != (len(TICKS), 2)
        or not np.isfinite(ball).all()
        or not np.isfinite(club).all()
    ):
        raise ValueError("Invalid projection labels")
    rest = project(clip["camera"], address(clip))
    if not np.allclose(ball[0], rest, atol=0.15):
        raise ValueError("Inconsistent projected address")
    impact = float(clip["impact_tick"])
    half = float(clip["exposure_s"]) * 120
    if abs(impact) > 0.5 or not 0 < half <= 0.5:
        raise ValueError("Unexpected impact time or shutter")

    def in_frame(points):
        return np.all(
            (points[:, :2] >= -0.5) & (points[:, :2] <= MID * 2 + 0.5), axis=1
        )

    def row_time(points):
        return TICKS + 240 * clip["readout_s"] * ((points[:, 1] + 0.5) / 540 - 0.5)

    wall = clip.get("first_contact_tick")
    bt = row_time(ball)
    moving = in_frame(ball) & (bt - half > impact) & (ball[:, 2] >= 2)
    if wall is not None:
        moving &= bt + half < wall
    if clip["stationary"]:
        moving[:] = False
    approach = in_frame(club) & (row_time(club) + half < impact)
    approach[0] = False  # The reference frame has no proposals by construction.
    return ball, club, moving, approach


def label(rows, clip, coverage=None):
    """Class zero is background. Ball regression is pixels and diameter ratio.

    Club regression is offset in address diameters. Nearby dark club edges can
    localize an interior face landmark without requiring a bright club center.
    """
    if split(clip) == "test":
        raise ValueError("Test labels are unavailable for fitting")
    if len(rows) != len(TICKS):
        raise ValueError("Incomplete candidate sequence")
    ball, club, moving, approach = targets(clip)
    d = ball[0, 2]
    if coverage is not None:
        coverage[:] = [0, int(moving.sum()), 0, int(approach.sum())]
    rng = np.random.default_rng(clip["seed"])
    for i, frame in enumerate(rows):
        if TICKS[i] == 0:
            continue
        samples = []
        found_ball = found_club = False
        for row in frame:
            index, x, y, size, *features = row
            if index != i or len(features) != N_FEATURES or size <= 0:
                raise ValueError("Unexpected component layout")
            tx, ty, td = ball[i]
            cx, cy = club[i]
            if (
                moving[i]
                and np.hypot(tx - x, ty - y) <= min(3.5, 0.34 * td)
                and 0.35 < td / size < 3.2
            ):
                found_ball = True
                yield features, [1, tx - x, ty - y, td / size, 0, 0]
            elif approach[i] and np.hypot(cx - x, cy - y) <= 1.18 * d:
                found_club = True
                yield features, [2, 0, 0, 0, (cx - x) / d, (cy - y) / d]
            else:
                samples.append(features)
        if coverage is not None:
            coverage[0] += int(found_ball)
            coverage[2] += int(found_club)
        # Retain in-frame hard negatives. Keep changing backgrounds bounded.
        for j in rng.choice(len(samples), min(len(samples), 18), replace=False):
            yield samples[j], [0, 0, 0, 0, 0, 0]


def cache_key(clip, tool_sha):
    raw = json.dumps(clip, sort_keys=True, allow_nan=False).encode()
    return hashlib.sha256(
        raw + tool_sha.encode() + digest(Path(__file__)).encode()
    ).hexdigest()


def training_inventory(root):
    # The inventory alone checks the identities. Audit source bytes, transport,
    # lens, timing, tee and launch geometry even when using a warm feature cache.
    from . import lead_rtx_audit

    items = inventory(root)
    lead_rtx_audit.check_entries(items, verify_video=False, home=False)
    return items


def checked_cache(path):
    """Read a single snapshot. A renamed archive cannot masquerade as this clip."""
    if path.is_symlink():
        raise ValueError("Indirect Lead feature cache")
    with np.load(path, allow_pickle=False) as data:
        if (
            set(data.files) != {"x", "y", "coverage", "key"}
            or data["key"].item() != path.stem
        ):
            raise ValueError(
                "Changed or deprecated Lead feature archive. Extract again."
            )
        x, y, coverage = data["x"], data["y"], data["coverage"]
        if (
            x.shape != (len(y), N_FEATURES)
            or y.shape != (len(x), 6)
            or coverage.shape != (4,)
        ):
            raise ValueError("Invalid Lead feature layout")
        return x, y, coverage


def extract(root, tool, cache):
    clips, _, summary = training_inventory(root)
    cache.mkdir(parents=True, exist_ok=True)
    print(summary, flush=True)
    binary = digest(tool)
    with bridge(tool) as measure:
        for i, (_, path, clip) in enumerate(clips):
            if split(clip) == "test":
                continue
            target = cache / (cache_key(clip, binary) + ".npz")
            if target.is_file():
                checked_cache(target)
                continue
            rest = project(clip["camera"], address(clip)).tolist()
            samples = measure(read(path, clip), TICKS / 240, rest, clip["readout_s"])
            coverage = []
            data = list(label(samples, clip, coverage))
            x = np.asarray([a for a, _ in data], np.float32).reshape(-1, N_FEATURES)
            y = np.asarray([b for _, b in data], np.float32).reshape(-1, 6)
            partial = target.with_suffix(".tmp")
            with partial.open("wb") as stream:
                np.savez_compressed(
                    stream, x=x, y=y, coverage=coverage, key=target.stem
                )
            partial.replace(target)
            if i % 10 == 0:
                print("Extracted", i + 1, "of", len(clips), flush=True)


def raw_monitor(path):
    """Read only raw launch measurements from the nominated training date."""
    records = json.loads(path.read_bytes())
    shots = []
    rows = []
    for stroke in records["strokes"]:
        when = datetime.fromisoformat(stroke["time"])
        if (
            when.utcoffset() is None
            or when.astimezone(ZoneInfo("America/New_York")).date().isoformat()
            != "2026-12-15"
        ):
            raise ValueError("Expected the December 15 training visit only")
        raw = stroke["measurement"]
        point = [raw["ballSpeed"] / 0.44704, raw["launchAngle"], raw["launchDirection"]]
        if not np.isfinite(point).all() or not (
            0 < point[0] <= 230 and abs(point[1]) <= 90 and abs(point[2]) <= 180
        ):
            raise ValueError("Invalid raw launch reference")
        shots.append(point)
        sha = hashlib.sha256(json.dumps(stroke, sort_keys=True).encode()).hexdigest()
        key = "monitor-" + sha[:20]
        rows.append(
            dict(
                event_id=key,
                family_id=key,
                dataset="raw-monitor",
                version="1",
                split="train",
                modality="monitor",
                day="2026-12-15",
                asset_sha256=sha,
            )
        )
    if len(shots) != 24 or records["strokeCount"] != len(shots):
        raise ValueError("Expected 24 raw training references")
    return np.asarray(shots), rows


def relevance(clips, shots):
    """A weak kernel on measured launch combinations. Controls retain unit weight."""
    result = {}
    for token, _, clip in clips:
        if split(clip) != "train" or clip["stationary"]:
            continue
        launch = clip["launch"]
        point = [launch["speed_mph"], launch["elevation_deg"], launch["direction_deg"]]
        delta = (shots - point) / [18, 10, 5]
        result[token] = float(np.exp(-0.5 * np.sum(delta**2, axis=1)).mean())
    if not result or not np.isfinite(list(result.values())).all():
        raise ValueError("Invalid training launch distribution")
    avg = max(1e-8, np.mean(list(result.values())))
    return {
        k: float(np.clip(0.5 + 0.5 * v / avg, 0.75, 1.5)) for k, v in result.items()
    }


def augment_scale(x, y, seed):
    """Approximate image magnification in training-only component features.

    Scale pixel widths, variances and ball offsets together. The signed time
    profile and club offsets already share the resting ball's local unit.
    This stress augmentation does not replace renders through the target lens.
    """
    rng = np.random.default_rng(seed)
    scale = np.where(
        rng.random(len(x)) < 0.33, rng.uniform(0.8, 2.2, len(x)), 1
    ).astype(np.float32)[:, None]
    x = x.copy()
    y = y.copy()
    x[:, [0, 1, 2, 14]] *= scale
    x[:, 18:21] *= scale**2
    y[:, 1:3] = np.clip(y[:, 1:3] * scale, -4, 4)
    return x, y


def examples(clips, tool_sha, cache, group, weights=None):
    if group not in ("train", "dev"):
        raise ValueError("Only train and dev samples may be opened")
    x, y, importance = [], [], []
    counts_px = np.zeros(4, dtype=np.int64)
    for token, _, clip in clips:
        if split(clip) == group:
            features, targets_for_clip, coverage = checked_cache(
                cache / (cache_key(clip, tool_sha) + ".npz")
            )
            x.append(features)
            y.append(targets_for_clip)
            counts_px += coverage
            importance.append(
                np.full(len(features), (weights or {}).get(token, 1.0), np.float32)
            )
    if not x:
        raise ValueError(f"No {group} clips")
    x, y = np.concatenate(x), np.concatenate(y)
    counts = np.bincount(y[:, 0].astype(int), minlength=3)
    print(
        group,
        "proposed and projected ball, club frames",
        counts_px,
        "sampled background / ball / club",
        counts,
        flush=True,
    )
    if np.any(counts < 2) or not np.isfinite(x).all() or not np.isfinite(y).all():
        raise ValueError("Insufficient observations to fit all tasks")
    return x, y, np.concatenate(importance)


def normalize(features):
    """Tie normalization across time so motion has one physical scale."""
    mean = features.mean(axis=0)
    std = features.std(axis=0)
    frames = features[:, 28:].reshape(-1, 15)
    mean[28:] = np.tile(frames.mean(axis=0), 5)
    std[28:] = np.tile(frames.std(axis=0), 5)
    return mean, 1 / np.maximum(std, 1e-3)


def network():
    import torch
    from torch import nn

    class Temporal(nn.Module):
        def __init__(self):
            super().__init__()
            self.temporal = nn.Conv1d(15, 12, 3)
            self.first = nn.Linear(28 + 12 * 3, 48)
            self.second = nn.Linear(48, 32)
            self.output = nn.Linear(32, 8)
            self.dropout = nn.Dropout(0.08)

        def forward(self, x):
            radial = x[:, 28:].reshape(-1, 5, 15).transpose(1, 2)
            context = self.temporal(radial).relu().transpose(1, 2).flatten(1)
            combined = torch.cat((x[:, :28], context), dim=1)
            hidden = self.dropout(self.first(combined).relu())
            return self.output(self.second(hidden).relu())

    return Temporal()


def export(model, mean, scale, ball_threshold=0.38, club_threshold=0.38):
    def layer(dense):
        w = dense.weight.detach()
        if w.ndim == 3:
            w = w.transpose(1, 2)
        return dict(weights=w.flatten().tolist(), bias=dense.bias.detach().tolist())

    return dict(
        schema=SCHEMA,
        mean=mean.tolist(),
        scale=scale.tolist(),
        temporal=layer(model.temporal),
        first=layer(model.first),
        second=layer(model.second),
        output=layer(model.output),
        ballThreshold=ball_threshold,
        clubThreshold=club_threshold,
    )


def objective(prediction, y, weights, importance):
    from torch.nn import functional as f

    which = y[:, 0].long()
    factors = importance * weights[which]
    loss = (
        f.cross_entropy(prediction[:, :3], which, reduction="none") * factors
    ).sum() / factors.sum()

    def regression(mask, pred, target, beta):
        diff = f.smooth_l1_loss(
            pred[mask], target[mask], beta=beta, reduction="none"
        ).mean(1)
        return (importance[mask] * diff).sum() / importance[mask].sum().clamp_min(1e-6)

    ball, club = which == 1, which == 2
    loss = loss + 0.3 * regression(ball, prediction[:, 3:5], y[:, 1:3], 1)
    loss = loss + regression(ball, prediction[:, 5:6], y[:, 3:4], 0.2)
    return loss + 0.5 * regression(club, prediction[:, 6:], y[:, 4:], 0.3)


def fit(root, tool, cache, output, seed, epochs, monitor=None, scale_jitter=False):
    import torch

    clips, rows, audit = training_inventory(root)
    tool_sha = digest(tool)
    factors = {}
    ref = None
    if monitor:
        shots, reference_rows = raw_monitor(monitor)
        rows += reference_rows
        combined = check(rows, require_hashes=True)
        factors = relevance(clips, shots)
        ref = dict(
            sha256=digest(monitor),
            inventory=combined,
            reference_count=len(shots),
            min_weight=min(factors.values()),
            max_weight=max(factors.values()),
        )
    train, train_y, relevance_train = examples(clips, tool_sha, cache, "train", factors)
    dev, dev_y, relevance_dev = examples(clips, tool_sha, cache, "dev")
    importance = torch.tensor(relevance_train)
    valid_weights = torch.tensor(relevance_dev)
    if scale_jitter:
        train, train_y = augment_scale(train, train_y, seed)
    mean, scale = normalize(train)
    torch.set_num_threads(2)
    torch.manual_seed(seed)
    model = network()
    optimizer = torch.optim.AdamW(model.parameters(), lr=0.003, weight_decay=0.003)
    counts = torch.bincount(torch.from_numpy(train_y[:, 0]).long())
    weights = (counts[0] / counts).sqrt().clamp(0.5, 12)
    x = torch.tensor(np.clip((train - mean) * scale, -6, 6))
    y = torch.tensor(train_y)
    valid = torch.tensor(np.clip((dev - mean) * scale, -6, 6))
    reference = torch.tensor(dev_y)
    history = []
    best = None
    for epoch in range(1, epochs + 1):
        model.train()
        for indices in torch.randperm(len(x)).split(512):
            optimizer.zero_grad(set_to_none=True)
            out = model(x[indices])
            loss = objective(out, y[indices], weights, importance[indices])
            loss.backward()
            torch.nn.utils.clip_grad_norm_(model.parameters(), 5)
            optimizer.step()
        model.eval()
        with torch.no_grad():
            prediction = torch.cat([model(batch) for batch in valid.split(1024)])
            score = objective(prediction, reference, weights, valid_weights).item()
        if not np.isfinite(score):
            raise ValueError("Non-finite dev score")
        history.append(score)
        if best is None or score < best["loss"]:
            best = dict(epoch=epoch, loss=score, model=export(model, mean, scale))
        if epoch % 10 == 0:
            print(epoch, "dev loss", round(score, 5), flush=True)
    if best is None:
        raise ValueError("Expected positive epochs")
    output.mkdir()
    with (output / "inventory.jsonl").open("x") as f:
        for row in rows:
            print(json.dumps(row, sort_keys=True), file=f)
    path = output / "LeadTemporal.json"
    write(path, best.pop("model"))
    receipt = dict(
        **best,
        **model_source.provenance(audit["plans"]),
        seed=seed,
        dev_loss=history,
        audit=audit,
        detector=tool_sha,
        model=digest(path),
        training_rows=len(x),
        monitor=ref,
        scale_jitter=scale_jitter,
        development_rows=len(valid),
    )
    write(output / "fit.json", receipt)
    print("Frozen", path, "epoch", best["epoch"], "loss", best["loss"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("extract", "fit"))
    parser.add_argument("root", type=Path)
    parser.add_argument("tool", type=Path)
    parser.add_argument("cache", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--epochs", type=int, default=40)
    parser.add_argument(
        "--monitor",
        type=Path,
        help="Local December 15 raw TrackMan export, training only",
    )
    parser.add_argument("--scale-jitter", action="store_true")
    parser.add_argument("--seed", type=int, default=5391)
    args = parser.parse_args()
    if args.action == "extract":
        extract(args.root, args.tool, args.cache)
    else:
        if args.output is None:
            parser.error("Provide a new --output directory")
        fit(
            args.root,
            args.tool,
            args.cache,
            args.output,
            args.seed,
            args.epochs,
            args.monitor,
            args.scale_jitter,
        )


if __name__ == "__main__":
    main()
