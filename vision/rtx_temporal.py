"""Per-position causal strike classifiers. Decode full pairs before making decisions."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
from pathlib import Path

import numpy as np
from sklearn.ensemble import ExtraTreesClassifier

from vision.rtx_data import VIEWS, clips, indoor, labels, sources
from vision.temporal_features import STATES, STRIKE, peaks, signals, window
from vision.temporal_infer import decisions
from vision.temporal_model import (
    MODELS,
    THRESHOLDS,
    Forest,
    export,
    sample,
    sensor_floor,
)
from vision.temporal_score import match, phone
from vision.temporal_stream import checksum, opaque, read, write


def target(poses, contact, kind):
    """Use placement and pass annotations for supervision only."""
    t = np.asarray(poses)
    phase = np.arange(len(t)) - contact
    y = np.full(len(t), STATES.index("empty"))
    y[t == 0] = STATES.index("stationary")
    y[((t >= 5) & (t <= 10)) | ((phase >= -7) & (phase < 1))] = STATES.index(
        "obstructed"
    )
    if kind == "strike":
        y[(phase >= 1) & (phase < 6)] = STRIKE
        y[(phase >= 6) & (phase < 10)] = STATES.index("departing")
    elif kind in ("practice", "whiff"):
        y[(phase >= 1) & (phase < 10)] = STATES.index("practice")
    else:
        raise ValueError("Unknown action")
    return y


def playback(poses, indices, key):
    # Reproduce dwell times as repeated frames. Apply a camera bump independently
    # of contact. No per-shot callback, marker or reset inside the resulting pair.
    bank = np.concatenate(poses)
    if any(not 0 <= k < 27 for ticks in indices for k in ticks):
        raise ValueError("Unknown pose")
    idx = np.concatenate([np.asarray(t) + 27 * j for j, t in enumerate(indices)])
    frames = bank[idx]
    rng = np.random.default_rng(int(key[:16], 16))
    for _ in range(int(rng.integers(1, 4))):
        start = int(rng.integers(0, len(idx) - 25))
        end = start + int(rng.integers(4, 24))
        u, v = rng.integers(-5, 6, 2)
        frames[start:end] = frames[start:end][:, np.clip(np.arange(192) + v, 0, 191)][
            :, :, np.clip(np.arange(192) + u, 0, 191)
        ]
    return frames


def pairs(root, split):
    order = read(root / "timeline" / (split + ".json"))
    groups = {
        (a["event_id"], a["view"]): a["family_id"]
        for a in read(root / "protocol/inventory.json")
        if a["split"] == split
    }
    pending = {}
    for code, view, bank in clips(root, split):
        family = groups.pop((code, view))
        key = opaque(family, view)
        if key not in pending:
            pending[key] = (code, bank)
            continue
        prev, first = pending.pop(key)
        yield (
            (prev, code),
            view,
            playback([first, bank], [order[prev], order[code]], key),
        )
    if pending or groups:
        raise ValueError("Incomplete paired videos")


def add_sample(bucket, voltage, y, rng):
    if len(voltage) != len(y):
        raise ValueError("Mismatched annotations")
    take = sample(y, rng)
    features = window(sensor_floor(voltage, rng) if rng.random() < 0.7 else voltage)
    bucket.append((features[take], y[take]))


def choose(counts):
    loss = counts[:, 1] + 3 * counts[:, 2]
    return int(np.flatnonzero(loss == loss.min())[-1])


def counts_for(p, truth):
    rows = []
    for h in THRESHOLDS:
        alerts = np.asarray(list(peaks(p, h)))
        hits = sum(int(np.any((alerts >= k - 2) & (alerts <= k + 32))) for k in truth)
        rows.append([hits, len(truth) - hits, len(alerts) - hits])
    return np.asarray(rows)


def load_models(path):
    return {name: Forest(path / (name + ".npz")) for name in MODELS}


def train(root):
    from vision.scene_policy import deprecated

    deprecated("rtx_temporal.train")


def _train_archived(root):
    import cv2

    cv2.setNumThreads(1)
    out = root / "temporal"
    out.mkdir()
    rng = np.random.default_rng(77106)
    samples = {v: [] for v in VIEWS}
    truth = labels(root, "train")
    for n, (events, view, frames) in enumerate(pairs(root, "train"), 1):
        actions = [truth[k] for k in events]
        y = np.concatenate([target(a["ticks"], a["frame"], a["kind"]) for a in actions])
        add_sample(samples[view], signals(frames)[0], y, rng)
        if n % 150 == 0:
            print("Training stream", n, flush=True)
    stats = {}
    models = {}
    for view in VIEWS:
        native = indoor(root, view)[0]
        # All views share the one recorded pilot and its contact phase.
        pilot = target(np.where(np.arange(len(native)) < 128, 0, 4), 127.5, "strike")
        add_sample(samples[view], signals(native)[0], pilot, rng)
        x, y = (np.concatenate(k) for k in zip(*samples.pop(view), strict=True))
        if not np.isfinite(x).all():
            raise ValueError("Invalid features")
        stats[view] = {
            "rows": len(y),
            "states": dict(zip(STATES, np.bincount(y).tolist(), strict=True)),
        }
        folder = out / view
        folder.mkdir()
        for name in MODELS:
            values = x if name == "temporal" else x[:, :33]
            learner = ExtraTreesClassifier(
                n_estimators=48,
                max_depth=16,
                min_samples_leaf=3,
                random_state=721,
                n_jobs=2,
            )
            learner.fit(values, y)
            f = folder / (name + ".npz")
            export(f, learner)
            if not np.allclose(
                Forest(f).predict(values[::151]),
                learner.predict_proba(values[::151]),
                atol=1e-10,
            ):
                raise ValueError("Reload mismatch")
            stats[view][name] = checksum(f)
        print("Fitted", view, len(y), flush=True)
        models[view] = load_models(folder)
    dev = labels(root, "dev")
    counts = {
        (v, name): np.zeros((len(THRESHOLDS), 3), int) for v in VIEWS for name in MODELS
    }
    for events, v, frames in pairs(root, "dev"):
        raw, _ = signals(frames)
        refs = []
        start = 0
        for code in events:
            a = dev[code]
            if a["kind"] == "strike":
                refs.append(start + a["frame"])
            start += a["frames"]
        for name, history in MODELS.items():
            p = models[v][name].predict(window(raw, history))[:, STRIKE]
            counts[v, name] += counts_for(p, refs)
    for v in VIEWS:
        selected = {}
        for name in MODELS:
            c = counts[v, name]
            j = choose(c)
            selected[name] = dict(
                threshold=float(THRESHOLDS[j]),
                selected=c[j].tolist(),
                counts=c.tolist(),
                grid=THRESHOLDS.tolist(),
            )
            print(v, name, selected[name]["threshold"], selected[name]["selected"])
        write(out / v / "thresholds.json", selected)
    prev = sources(root)[0] / "models"
    stats["reference"] = {
        k: checksum(prev / k) for k in ("thresholds.json", "single.npz", "temporal.npz")
    }
    write(out / "training.json", stats)


def predict(root):
    import cv2

    cv2.setNumThreads(1)
    out = root / "temporal"
    prev = sources(root)[0]
    ref = prev / "models"
    if any(
        checksum(ref / k) != v
        for k, v in read(out / "training.json")["reference"].items()
    ):
        raise ValueError("Changed reference")
    models = {
        v: (load_models(out / v), read(out / v / "thresholds.json")) for v in VIEWS
    }
    pooled = load_models(ref), read(ref / "thresholds.json")

    def infer(pixels, times, v):
        raw, _ = signals(pixels)
        result = decisions(raw, pixels, times, *models[v])
        result.update(
            {
                "prior_" + name: items
                for name, items in decisions(raw, pixels, times, *pooled).items()
            }
        )
        return result

    streams = []
    for codes, v, frames in pairs(root, "test"):
        streams.append(
            dict(
                events=codes, view=v, frames=len(frames), results=infer(frames, None, v)
            )
        )
    real = prev / "provenance/real"
    replay = {}
    expected = {
        (r["family_id"], r["view"]): r["asset_sha256"]
        for r in read(root / "protocol/supplement.json")
        if r.get("variant") == "temporal-192"
    }
    for rec in read(real / "recipe.json"):
        path = real / "inputs" / rec["file"]
        if path.name in replay:
            raise ValueError("Repeated replay")
        digest = checksum(path)
        if expected.pop((rec["family"], rec["view"]), None) != digest:
            raise ValueError("Replay differs from original reviewed camera file")
        with np.load(path, allow_pickle=False) as clip:
            frames, times = clip["pixels"], clip["times"]
        replay[path.name] = dict(
            results=infer(frames, times, rec["view"]),
            times=times.tolist(),
            sha256=digest,
        )
    if expected:
        raise ValueError("Incomplete real playback")
    write(out / "predictions.json", dict(synthetic=streams, replay=replay))


def assess(truth, streams, model):
    pending = {(token, v) for token in truth for v in VIEWS}
    rows = []
    for s in streams:
        start = 0
        events = s["events"]
        alarms = s["results"][model]
        if len(events) != 2 or len({truth[k]["family"] for k in events}) != 1:
            raise ValueError("Broken pair")
        for token in events:
            v = s["view"]
            pending.remove((token, v))
            a = truth[token]
            end = start + a["frames"]
            calls = [item for item in alarms if start <= item["trigger"] < end]
            t = start + a["frame"]
            rows.append(
                dict(
                    view=v,
                    club=a["club"],
                    event_id=token,
                    family_id=a["family"],
                    **match(calls, a["kind"], t, t, a["frames"] / 240),
                )
            )
            start = end
        if start != s["frames"] or any(not 0 <= x["trigger"] < start for x in alarms):
            raise ValueError("Invalid clock")
    if pending:
        raise ValueError("Incomplete cameras")
    return rows


def summarize(rows):
    hits = [r for r in rows if r["kind"] == "strike"]
    controls = [r for r in rows if r["kind"] != "strike"]
    errs = [abs(r["frame_error"]) for r in hits if r["frame_error"] is not None]
    extra = sum(r["extra"] for r in rows)
    fp = sum(r["detected"] for r in controls)
    return dict(
        strikes=len(hits),
        tp=sum(r["detected"] for r in hits),
        controls=len(controls),
        fp=fp,
        extra=extra,
        false_alarms=extra + fp,
        timed=len(errs),
        timing_mae_frames=float(np.mean(errs)) if errs else None,
        seconds=sum(r["duration_s"] for r in rows),
    )


def score(root):
    out = root / "temporal"
    prediction = read(out / "predictions.json")
    truth = labels(root, "test")
    real = sources(root)[0] / "provenance/real/truth.json"
    if checksum(real) != read(sources(root)[0] / "protocol/references.json")["phone"]:
        raise ValueError("Changed historical replay references")
    reports = {}
    for name in [*MODELS, *("prior_" + k for k in MODELS)]:
        synthetic = assess(truth, prediction["synthetic"], name)
        replay = phone(real, prediction["replay"], name)
        reports[name] = {}
        for key, rows in (("synthetic", synthetic), ("replay", replay)):
            reports[name][key] = {
                v: summarize([r for r in rows if r["view"] == v]) for v in VIEWS
            }
        reports[name]["by_club"] = {
            c: {
                v: summarize(
                    [r for r in synthetic if r["view"] == v and r["club"] == c]
                )
                for v in VIEWS
            }
            for c in sorted({r["club"] for r in synthetic})
        }
    write(out / "scores.json", reports)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("action", choices=("train", "predict", "score"))
    args = parser.parse_args()
    {"train": train, "predict": predict, "score": score}[args.action](args.root)


if __name__ == "__main__":
    main()
