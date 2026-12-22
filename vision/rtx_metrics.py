"""Conditional single-camera regression on aligned 240 Hz RTX impact crops.

Each view gets independent scalar regressors. The club and measured tee gap
are operator settings. The visual features use only the seated, background
and pass images. There is no trigger or impact search in this experiment.
In particular, spin is inferred from appearance and motion, not resolved
from markings. Landing labels come from the simulated flight model.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
from collections import Counter, defaultdict
from pathlib import Path

import numpy as np

from vision import measurement_score
from vision.temporal_stream import checksum, read, write

FIELDS = (
    "ball_mph",
    "elevation_deg",
    "direction_deg",
    "spin_rpm",
    "axis_deg",
    "club_mph",
    "path_deg",
    "attack_deg",
    "face_deg",
    "loft_deg",
    "lateral_mm",
    "height_mm",
    "carry_yd",
    "offline_yd",
)
TREES = 48
DEPTH = 11
SEED = 191248
SCOPE = (
    "Conditional on an aligned simulated pass and the user-selected club and tee gap. "
    "All targets are inferred. Control windows also receive conditional outputs. "
    "These are not trigger predictions or live iPhone measurements."
)


def targets(row):
    """Extract engine truth, never projected club/ball poses or fitted values."""
    e = row["event"]
    launch, delivery = e["launch"], e["delivery"]
    if row["kind"] != "strike" or delivery["club"] != row["club"]:
        raise ValueError("Need an aligned strike label")
    y = np.array(
        [
            *(launch[k] for k in ("speed", "loft", "direction", "spin", "axis")),
            *(
                delivery[k]
                for k in (
                    "clubSpeed",
                    "path",
                    "attack",
                    "face",
                    "dynamicLoft",
                    "side",
                    "height",
                )
            ),
            e["carry"],
            e["offline"],
        ],
        dtype=float,
    )
    if y.shape != (len(FIELDS),) or not np.isfinite(y).all():
        raise ValueError("Missing simulated metric")
    return y


def _ball(image, background, anchor=None):
    """Find a compact light, yellow or orange disk relative to the empty mat."""
    import cv2

    red = image[:, :, 0]
    delta = cv2.subtract(red, background)
    # Contrast relative to empty ground suppresses bright turf and the tee.
    mask = (delta > 50) & (red > 106)
    n, _, stats, centers = cv2.connectedComponentsWithStats(mask.astype(np.uint8))
    best, result = -np.inf, None
    for k in range(1, n):
        x, y, w, h, area = map(int, stats[k])
        if min(w, h) < 3 or max(w, h) > 28 or area < 17 or area > 380:
            continue
        cx, cy = centers[k]
        radius = np.sqrt(area / np.pi)
        score = min(w, h) / max(w, h) + area / (w * h)
        if anchor is None:
            if not (16 <= cx < 176 and 16 <= cy < 176):
                continue
            score += min(area / 80, 1)
        else:
            ax, ay, r, color = anchor
            if cy > ay + 10 or radius > 1.5 * r:
                continue
            # An isolated shaft reflection can otherwise outrank a moving ball.
            rgb = image[round(cy), round(cx)].astype(float)
            score -= abs(radius / r - 1) + np.abs(rgb - color).mean() / 90
        if score > best and score > 0.45:
            best = score
            result = (cx, cy, radius, image[round(cy), round(cx)].astype(float))
    return result


def _head(image, reference, ball):
    """Dense moving region around the head, rejecting fine shaft and turf edges."""
    import cv2

    red, green, blue = cv2.split(cv2.absdiff(image, reference))
    change = cv2.max(red, cv2.max(green, blue))
    # Dark cast shadows retain a green tint. A change of chroma is stronger
    # evidence for the opaque club than a change of brightness alone.
    r, g, b = cv2.split(image)
    mask = (change > 30) & (cv2.subtract(g, cv2.max(r, b)) < 14)
    moving = mask.astype(np.uint8) * 255
    if ball is not None:
        x, y, radius, _ = ball
        cv2.circle(moving, (round(x), round(y)), round(radius + 1), 0, -1)
    weight = cv2.boxFilter(moving, -1, (9, 9))
    _, peak, _, (x, y) = cv2.minMaxLoc(weight)
    if peak < 45:
        return None
    left, top = max(0, x - 17), max(0, y - 17)
    roi = np.s_[top : y + 18, left : x + 18]
    m = cv2.moments(cv2.bitwise_and(weight[roi], moving[roi]))
    mass = m["m00"]
    if mass == 0:
        return None
    return (
        left + m["m10"] / mass,
        top + m["m01"] / mass,
        mass / 255,
        m["mu20"] / mass,
        m["mu11"] / mass,
        m["mu02"] / mass,
    )


def _motion(points, scale):
    """Position differences only between adjacent observed pictures."""
    x = np.asarray([p[:2] if p is not None else (np.nan, np.nan) for p in points])
    vel = np.diff(x, axis=0)
    valid = np.isfinite(vel).all(axis=1)
    if not valid.any():
        return [0.0] * 8
    vel = vel[valid]
    vx, vy = np.median(vel, axis=0)
    return [
        len(vel),
        vx,
        vy,
        vx * scale,
        vy * scale,
        np.hypot(vx, vy) * scale,
        np.median(np.linalg.norm(vel, axis=1)) * scale,
        np.rad2deg(np.arctan2(-vy, vx)),
    ]


def features(poses):
    """Use fixed sample positions, never the true fractional impact phase."""
    if poses.dtype != np.uint8 or poses.shape != (27, 192, 192, 3):
        raise ValueError("Expected 27 RGB strike-zone images")
    seated, background = poses[0], poses[4]
    anchor = _ball(seated, background[:, :, 0])
    if anchor is None:
        return None
    x, y, r, _ = anchor
    # mph of image-plane motion at the resting depth, not a 3D speed reading.
    scale = 0.04267 * 240 / (2 * r * 0.44704)
    out = [x, y, r]
    flight = [_ball(frame, background[:, :, 0], anchor) for frame in poses[19:27]]
    # Nominal contact is picture 18. Fractional phase makes a one-interval
    # estimate noisy. Keep the anchored and the free differences separate.
    out.extend(_motion([anchor, *flight[:3]], scale))
    out.extend(_motion(flight[:5], scale))
    for j, p in enumerate(flight[:4], 1):
        if p is None:
            out.extend([0.0] * 5)
        else:
            dx, dy = (p[0] - x) * scale / j, (p[1] - y) * scale / j
            out.extend(
                [dx, dy, np.hypot(dx, dy), p[2] / r, np.rad2deg(np.arctan2(-dy, dx))]
            )
    out.append(sum(p is not None for p in flight))
    head = [
        _head(
            poses[i],
            seated if i <= 18 else background,
            None if i <= 18 else flight[i - 19],
        )
        for i in range(11, 27)
    ]
    out.extend(_motion(head[:8], scale))
    out.extend(_motion(head[4:8], scale))
    out.extend(_motion(head[7:12], scale))
    out.extend(
        [sum(h is not None for h in head[:7]), sum(h is not None for h in head[8:])]
    )
    for p in head[4:11]:
        if p is None:
            out.extend([0.0] * 6)
        else:
            out.extend([(p[0] - x) / r, (p[1] - y) / r, *(a / (r * r) for a in p[2:])])
    if not any(p is not None for p in head) and not any(
        p is not None and np.hypot(p[0] - x, p[1] - y) > r for p in flight
    ):
        return None
    return np.asarray(out, dtype=np.float32)


def observations(root, split):
    """Streaming RGB extraction. Keep only small vectors and operator settings."""
    from vision.rtx_data import VIEWS, clips, settings

    params = settings(root, split)
    data = {v: {} for v in VIEWS}
    for key, view, frames in clips(root, split):
        if key not in params or view not in data or key in data[view]:
            raise ValueError("Unexpected or duplicate clip")
        data[view][key] = features(frames)
    if not params or any(data[v].keys() != params.keys() for v in VIEWS):
        raise ValueError("Missing view or attempt")
    return params, data


def design(params, rows, ids, model):
    index = {c: i for i, c in enumerate(model["clubs"])}
    which = [index[params[k]["club"]] for k in ids]
    tee = [params[k]["teeMM"] for k in ids]
    raw = np.stack([rows[k] for k in ids])
    x = np.column_stack((tee, raw, raw - model["centers"][which])).astype(np.float32)
    if not np.isfinite(x).all():
        raise ValueError("Nonfinite image feature or tee setting")
    return x, model["baseline"][which]


def residuals(model, x):
    """Evaluate all outputs in parallel, retaining leaves at every further step."""
    node = model["roots"][None, :, :]
    sample = np.arange(len(x))[:, None, None]
    for _ in range(int(model["depth"])):
        value = x[sample, model["feature"][node]]
        node = np.where(
            value <= model["cut"][node], model["left"][node], model["right"][node]
        )
    return model["value"][node].mean(axis=-1, dtype=float)


def fit(x, y):
    from vision.scene_policy import deprecated

    deprecated("rtx_metrics.fit")


def _fit_archived(x, y):
    """Pack fitted trees into plain numeric arrays without executable pickles."""
    from sklearn.ensemble import ExtraTreesRegressor

    arrays = defaultdict(list)
    roots, expected = [], []
    offset = 0
    for i, response in enumerate(y.T):
        ensemble = ExtraTreesRegressor(
            n_estimators=TREES,
            max_depth=DEPTH,
            min_samples_leaf=3,
            max_features=0.32,
            random_state=SEED + i,
            n_jobs=1,
        ).fit(x, response)
        expected.append(ensemble.predict(x[:12]))
        starts = []
        for estimator in ensemble.estimators_:
            tree = estimator.tree_
            starts.append(offset)
            arrays["feature"].append(np.maximum(tree.feature, 0).astype(np.int16))
            arrays["cut"].append(tree.threshold)
            arrays["value"].append(tree.value[:, 0, 0].astype(np.float32))
            for name, child in (
                ("left", tree.children_left),
                ("right", tree.children_right),
            ):
                local = np.where(child < 0, np.arange(tree.node_count), child)
                arrays[name].append((local + offset).astype(np.int32))
            offset += tree.node_count
        roots.append(starts)
    model = dict(roots=np.asarray(roots, dtype=np.int32), depth=DEPTH)
    model.update({k: np.concatenate(v) for k, v in arrays.items()})
    if not np.allclose(
        residuals(model, x[:12]), np.column_stack(expected), atol=0.0002, rtol=1e-6
    ):
        raise ValueError("Packed forest predictions diverged")
    return model


def train(root):
    from vision.scene_policy import deprecated

    deprecated("rtx_metrics.train")


def _train_archived(root):
    from vision.rtx_data import labels

    dest = root / "metrics"
    dest.mkdir()
    truth = labels(root, "train")
    params, data = observations(root, "train")
    if params.keys() != truth.keys() or any(
        params[k][field] != r[field]
        for k, r in truth.items()
        for field in ("club", "teeMM")
    ):
        raise ValueError("Mismatched training settings")
    strikes = {k: targets(row) for k, row in truth.items() if row["kind"] == "strike"}
    clubs = sorted({row["club"] for row in params.values()})
    groups = [[k for k in strikes if params[k]["club"] == club] for club in clubs]
    if len(clubs) != 39 or any(len(ids) != 20 for ids in groups):
        raise ValueError(
            "Expected 20 training strikes per club across the complete bag"
        )
    y = np.stack(list(strikes.values()))
    baseline = np.stack(
        [np.median([strikes[k] for k in ids], axis=0) for ids in groups]
    )
    manifest = dict(
        scope=SCOPE,
        fields=FIELDS,
        train_strikes=len(strikes),
        train_controls_excluded=len(truth) - len(strikes),
        trees_per_field=TREES,
        depth=DEPTH,
        seed=SEED,
        baseline="Per-club medians over all training strikes",
        views={},
        files={},
    )
    for view, rows in data.items():
        ids = [k for k in strikes if rows[k] is not None]
        counts = Counter(params[k]["club"] for k in ids)
        if counts.keys() != set(clubs):
            raise ValueError("No readable training examples for at least one club")
        centers = np.stack(
            [
                np.median([rows[k] for k in group if rows[k] is not None], axis=0)
                for group in groups
            ]
        )
        model = dict(
            clubs=np.asarray(clubs),
            baseline=baseline,
            centers=centers,
            minimum=y.min(axis=0),
            maximum=y.max(axis=0),
        )
        x, base = design(params, rows, ids, model)
        model.update(fit(x, np.stack([strikes[k] for k in ids]) - base))
        path = dest / f"{view}.npz"
        with path.open("xb") as f:
            np.savez_compressed(f, **model)
        manifest["files"][path.name] = checksum(path)
        manifest["views"][view] = dict(
            reads=len(ids), by_club=dict(counts), bytes=path.stat().st_size
        )
        print(
            view, len(ids), "training strikes", path.stat().st_size, "bytes", flush=True
        )
    write(dest / "training.json", manifest)


def verify(dest):
    from vision.rtx_data import VIEWS

    manifest = read(dest / "training.json")
    if manifest["fields"] != list(FIELDS) or set(manifest["views"]) != set(VIEWS):
        raise ValueError("Metric model schema changed")
    for view in VIEWS:
        name = f"{view}.npz"
        if checksum(dest / name) != manifest["files"][name]:
            raise ValueError("Metric model changed")


def values(vector):
    return dict(zip(FIELDS, vector.tolist(), strict=True))


def predict(root):
    """No labels or action metadata are read while producing the returns."""
    dest = root / "metrics"
    verify(dest)
    params, data = observations(root, "test")
    records = []
    for view, rows in data.items():
        with np.load(dest / f"{view}.npz", allow_pickle=False) as f:
            model = dict(f)
        ids = [k for k in params if rows[k] is not None]
        predictions = {}
        if ids:
            x, base = design(params, rows, ids, model)
            y = np.clip(base + residuals(model, x), model["minimum"], model["maximum"])
            predictions = dict(zip(ids, map(values, y), strict=True))
        baseline = dict(
            zip(model["clubs"], map(values, model["baseline"]), strict=True)
        )
        for k, settings in params.items():
            club = settings["club"]
            records.append(
                dict(
                    event_id=k,
                    view=view,
                    club=club,
                    values=predictions.get(k),
                    baseline=baseline[club],
                )
            )
    write(dest / "predictions.json", records)
    write(
        dest / "receipt.json",
        {k: checksum(dest / k) for k in ("training.json", "predictions.json")},
    )


def _standard(truth, records):
    """Use the shared measurement protocol for launch, delivery, contact and spin."""
    meta = dict(
        schema=1,
        dataset="continuous",
        version="refit",
        mode="rendered",
        stage="raw",
        split="test",
    )
    roster = dict(**meta, rows=[])
    candidate = dict(**meta, run="rgb-forest", rows=[])
    baseline = dict(**meta, run="club-median", rows=[])
    for row in records:
        key = dict(event_id=row["event_id"], view=row["view"])
        label = truth[row["event_id"]]
        ref = row["reference"]
        roster["rows"].append(
            dict(
                **key,
                family_id=label["family"],
                kind="strike" if ref else "control",
                ball="regulation",
                club=row["club"],
                reference={k: ref[k] for k in measurement_score.FIELDS} if ref else {},
            )
        )
        for run, name in ((candidate, "values"), (baseline, "baseline")):
            data = row[name]
            result = dict(**key, values={})
            if data:
                result["values"] = {
                    k: dict(value=data[k], source="inferred")
                    for k in measurement_score.FIELDS
                }
            else:
                result["reason"] = "No resting ball or moving region"
            run["rows"].append(result)
    return measurement_score.score(roster, candidate, baseline)


def _intervals(gain, groups):
    """Paired mean absolute error improvement with whole family resampling."""
    family, index = np.unique(groups, return_inverse=True)
    if len(family) < 10:
        return None
    totals = np.zeros((len(family), len(FIELDS)))
    np.add.at(totals, index, gain)
    draw = np.random.default_rng(SEED).integers(len(family), size=(2000, len(family)))
    means = totals[draw].sum(axis=1) / np.bincount(index)[draw].sum(axis=1)[:, None]
    return np.percentile(means, [2.5, 97.5], axis=0).T


def summary(rows, intervals=False):
    strikes = [r for r in rows if r["reference"]]
    pairs = [r for r in strikes if r["values"] is not None]
    groups = [r["family"] for r in pairs]
    out = dict(
        strikes=len(strikes),
        controls=len(rows) - len(strikes),
        control_outputs=sum(
            not r["reference"] and r["values"] is not None for r in rows
        ),
        reads=len(pairs),
        no_reads=len(strikes) - len(pairs),
        read_families=len(set(groups)),
        coverage=len(pairs) / len(strikes) if strikes else None,
        metrics={},
    )
    if not pairs:
        out["metrics"] = {
            k: dict(
                n=0, mae=None, p95=None, bias=None, baseline_mae=None, baseline_p95=None
            )
            for k in FIELDS
        }
        return out

    def errors(name):
        d = np.array([[r[name][k] - r["reference"][k] for k in FIELDS] for r in pairs])
        axis = FIELDS.index("axis_deg")
        d[:, axis] = (d[:, axis] + 180) % 360 - 180
        return d

    signed = errors("values")
    absolute, base = np.abs(signed), np.abs(errors("baseline"))
    ci = _intervals(base - absolute, groups) if intervals else None
    limits = np.percentile([absolute, base], 95, axis=1)
    for i, field in enumerate(FIELDS):
        out["metrics"][field] = dict(
            n=len(pairs),
            mae=float(absolute[:, i].mean()),
            p95=float(limits[0, i]),
            bias=float(signed[:, i].mean()),
            baseline_mae=float(base[:, i].mean()),
            baseline_p95=float(limits[1, i]),
            mae_gain_95=None if ci is None else ci[i].tolist(),
        )
    return out


def summarize(truth, predictions, views):
    pending = {(k, v) for k in truth for v in views}
    rows = []
    for p in predictions:
        key = p["event_id"], p["view"]
        if key not in pending:
            raise ValueError("Duplicate or unknown prediction")
        pending.remove(key)
        label = truth[key[0]]
        if p["club"] != label["club"] or label["kind"] not in (
            "strike",
            "practice",
            "whiff",
        ):
            raise ValueError("Wrong club or unknown attempt type")
        ref = values(targets(label)) if label["kind"] == "strike" else None
        rows.append(dict(p, reference=ref, family=label["family"]))
    if pending:
        raise ValueError("Missing return, include no-reads")

    def per_club(group):
        grouped = defaultdict(list)
        for row in group:
            grouped[row["club"]].append(row)
        return {k: summary(g) for k, g in grouped.items()}

    by_view = {}
    for view in views:
        subset = [r for r in rows if r["view"] == view]
        by_view[view] = dict(
            **summary(subset, intervals=True), by_club=per_club(subset)
        )
    return dict(
        scope=SCOPE,
        events=len(truth),
        by_view=by_view,
        comparison="Per-camera primary results. Errors in field units on common strike reads. "
        "Positive gain favors RGB over training club medians. Paired 95% intervals use 2000 family resamples. "
        "Overall and by_club are descriptive camera counts with repeated views of the same swings.",
        overall=summary(rows),
        by_club=per_club(rows),
        measurement=_standard(truth, rows),
    )


def score(root):
    from vision.rtx_data import VIEWS, labels

    dest = root / "metrics"
    verify(dest)
    receipt = read(dest / "receipt.json")
    for name in ("training.json", "predictions.json"):
        if receipt[name] != checksum(dest / name):
            raise ValueError("Changed metric predictions or training record")
    predictions = read(dest / "predictions.json")
    result = summarize(labels(root, "test"), predictions, VIEWS)
    write(dest / "scores.json", result)
    print(
        "Conditional strike reads",
        {k: v["reads"] for k, v in result["by_view"].items()},
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("action", choices=("train", "predict", "score"))
    args = parser.parse_args()
    if args.action != "score":
        import cv2

        cv2.setNumThreads(1)
    {"train": train, "predict": predict, "score": score}[args.action](args.root)


if __name__ == "__main__":
    main()
