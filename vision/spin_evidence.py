"""Frozen, offline comparisons of spin estimated from launch, club and strike."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
import subprocess
from pathlib import Path

import numpy as np
from sklearn.ensemble import ExtraTreesRegressor

from evaluate import contact_history

# Speed, elevation, direction, club speed, attack, path, local loft, face,
# toe-positive side, height. mph, degrees and mm. No club labels or spin inputs.
SUBSETS = {
    "launch": (0, 1, 2),
    "motion": (0, 1, 2, 3, 4, 5),
    "strike": (0, 1, 2, 3, 4, 5, 8, 9),
    "face": (0, 1, 2, 3, 4, 5, 6, 7),
    "full": tuple(range(10)),
}


def features(x, name):
    values = x[:, SUBSETS[name]]
    speed, elevation, direction = values[:, :3].T
    cols = [values, speed * np.sin(np.deg2rad(elevation))]
    if name != "launch":
        club, attack, path = values[:, 3:6].T
        cols.extend(
            [
                speed / club,
                elevation - attack,
                direction - path,
                club * np.sin(np.deg2rad(elevation - attack)),
                club * np.sin(np.deg2rad(direction - path)),
            ]
        )
        if name in ("face", "full"):
            loft, face = values[:, 6:8].T
            cols.extend(
                [
                    loft - attack,
                    face - path,
                    club * np.sin(np.deg2rad(loft - attack)),
                    club * np.sin(np.deg2rad(face - path)),
                ]
            )
    return np.column_stack(cols)


def estimate(train, labels, name, x):
    """Predict spin vectors so the averaging is continuous across ±180°."""
    phi = np.deg2rad(labels[:, 1])
    vectors = labels[:, 0, None] * np.c_[np.cos(phi), np.sin(phi)]
    forest = ExtraTreesRegressor(n_estimators=128, min_samples_leaf=3, random_state=718)
    forest.fit(features(train, name), vectors)
    valid = np.isfinite(x[:, SUBSETS[name]]).all(1) & (x[:, 0] > 0)
    if name != "launch":
        valid &= x[:, 3] > 0
    out = np.full((len(x), 2), np.nan)
    if valid.any():
        a, b = forest.predict(features(x[valid], name)).T
        out[valid] = np.c_[np.hypot(a, b), np.rad2deg(np.arctan2(b, a))]
    return out


def blend(real, synthetic):
    """Equal model weights independent of the corpus size."""

    def polar(p):
        return p[:, 0] * np.exp(1j * np.deg2rad(p[:, 1]))

    vs = (polar(real) + polar(synthetic)) / 2
    return np.c_[np.abs(vs), np.angle(vs, deg=True)]


def errors(guess, truth):
    delta = guess - truth
    delta[:, 1] = (delta[:, 1] + 180) % 360 - 180
    return np.abs(delta)


def score(guess, truth):
    diff = errors(guess, truth)
    valid = diff[np.isfinite(diff).all(1)]
    return dict(
        total=len(diff),
        reads=len(valid),
        joint=int((valid < [100, 1]).all(1).sum()),
        mae=valid.mean(0).tolist() if len(valid) else None,
        p90=np.percentile(valid, 90, axis=0).tolist() if len(valid) else None,
    )


def paired(guess, baseline, truth):
    """Descriptive shot resampling only. Does not simulate new sessions."""
    d = errors(guess, truth) - errors(baseline, truth)
    d = d[np.isfinite(d).all(1)]
    if not len(d):
        return None
    idx = np.random.default_rng(81).integers(len(d), size=(2000, len(d)))
    limits = np.percentile(d[idx].mean(1), [2.5, 97.5], axis=0)
    return dict(n=len(d), delta=d.mean(0).tolist(), limits=limits.tolist())


def pilot(root, splits):
    m = json.loads((root / "manifest.json").read_text())
    if m["version"] != "spin-pilot-v1":
        raise ValueError("Unexpected pilot version")
    result, seen, families, strikes = {}, set(), set(), set()
    for split in splits:
        rows, digest = [], hashlib.sha256()
        with (root / f"{split}.jsonl").open("rb") as f:
            for line in f:
                digest.update(line)
                r = json.loads(line)
                if (
                    r["split"] != split
                    or r["version"] != "spin-pilot-v1"
                    or r["id"] in seen
                    or r["family"] in families
                ):
                    raise ValueError("Wrong or repeated pilot event")
                seen.add(r["id"])
                families.add(r["family"])
                launch, c = r["launch"], r["contact"]
                row = [
                    launch["speed"],
                    launch["loft"],
                    launch["direction"],
                    c["clubSpeed"],
                    c["attack"],
                    c["path"],
                    c["dynamicLoft"],
                    c["face"],
                    c["side"],
                    c["height"],
                    launch["spin"],
                    launch["axis"],
                ]
                strike = tuple(round(v, 7) for v in row[:10])
                if strike in strikes:
                    raise ValueError("Duplicate physical input")
                strikes.add(strike)
                rows.append(row)
        if (
            m["sha256"][split] != digest.hexdigest()
            or m["counts"][split] != len(rows)
            or not rows
        ):
            raise ValueError("Pilot manifest mismatch")
        a = np.array(rows, float)
        if (
            not np.isfinite(a).all()
            or (a[:, [0, 3]] <= 0).any()
            or (a[:, 10] < 0).any()
        ):
            raise ValueError("Invalid pilot data")
        result[split] = a[:, :10], a[:, 10:]
    return result


def date_holdout(dates, x, y):
    scores = {}
    for name in SUBSETS:
        pred = np.full_like(y, np.nan)
        for day in np.unique(dates):
            val = dates == day
            pred[val] = estimate(x[~val], y[~val], name, x[val])
        scores[name] = score(pred, y)
    return scores


def spin_flights(launch, predictions):
    """Only ball launch and spin reach the shared solver, in mph, deg and rpm."""
    batch = np.vstack([np.c_[launch, p] for p in predictions.values()])
    inputs = [row.tolist() if np.isfinite(row).all() else None for row in batch]
    script = Path(__file__).resolve().parents[1] / "course/engine/spin-flight.js"
    result = subprocess.run(
        ["node", str(script)],
        input=json.dumps(inputs, allow_nan=False),
        capture_output=True,
        text=True,
        check=True,
    )
    vals = json.loads(result.stdout)
    a = np.array([p if p is not None else [np.nan, np.nan] for p in vals])
    return dict(
        zip(predictions, a.reshape(len(predictions), len(launch), 2), strict=True)
    )


def experiment(train, synthetic, phone, reference, replay, motion, truth, check):
    # Phone predictors never see TrackMan fields. Throw away labels entirely
    # during inference. Separate counterfactuals replace one group at a time.
    cases = {"phone": phone, "reference": reference}
    for key, cols in {
        "loft": [6],
        "face": [7],
        "orientation": [6, 7],
        "strike": [8, 9],
        "motion": [3, 4, 5],
        "contact": list(range(3, 10)),
    }.items():
        v = phone.copy()
        v[:, cols] = reference[:, cols]
        cases["swap_" + key] = v
    cases["replay_motion"] = np.c_[phone[:, :3], motion, phone[:, 6:]]
    cases["simulated"] = check[0]
    panels = {k: {} for k in cases}
    all_x = np.vstack(list(cases.values()))
    breaks = np.cumsum([len(v) for v in cases.values()])[:-1]
    for name in SUBSETS:
        a, b = [estimate(x, y, name, all_x) for x, y in (train, synthetic)]
        for source, output in (("real", a), ("sim", b), ("blend", blend(a, b))):
            for key, part in zip(cases, np.split(output, breaks), strict=True):
                panels[key][source + "_" + name] = part
    direct = panels.pop("phone")
    direct["replay"] = replay
    direct["legacy_motion"] = panels.pop("replay_motion")["real_motion"]
    direct["motion_fallback"] = np.where(
        np.isfinite(direct["legacy_motion"]),
        direct["legacy_motion"],
        direct["real_launch"],
    )
    phone_scores = {k: score(v, truth) for k, v in direct.items()}
    controls = {k: v["real_full"] for k, v in panels.items() if k.startswith("swap_")}
    controls.update(
        {
            "measured_rate": np.c_[truth[:, 0], replay[:, 1]],
            "measured_axis": np.c_[replay[:, 0], truth[:, 1]],
            "measured_spin": truth,
        }
    )
    sim = {k: score(v, check[1]) for k, v in panels["simulated"].items()}
    diagnostic = panels["reference"]
    common = np.isfinite(reference).all(1) & np.isfinite(phone).all(1)
    paired_board = {
        k: score(v[common], truth[common])
        for k, v in {
            **controls,
            **{"tm_" + k: v for k, v in diagnostic.items()},
            **{"phone_" + k: v for k, v in direct.items() if k != "legacy_motion"},
        }.items()
    }
    report = dict(
        phone=phone_scores,
        simulated=sim,
        complete_contact=paired_board,
        vs_launch={
            k: paired(v, direct["real_launch"], truth) for k, v in direct.items()
        },
        vs_replay={k: paired(v, replay, truth) for k, v in direct.items()},
    )
    return report, direct, controls


def landing_scores(prediction, reference):
    ok = np.isfinite(np.c_[prediction, reference]).all(1)
    diff = np.abs(prediction[ok] - reference[ok])

    def xy(a):
        carry, side = a[ok].T
        return np.c_[np.sqrt(np.maximum(0, carry**2 - side**2)), side]

    miss = np.linalg.norm(xy(prediction) - xy(reference), axis=1)
    return dict(
        reads=int(ok.sum()),
        mae=diff.mean(0).tolist() if len(diff) else None,
        radial_miss=float(miss.mean()) if len(miss) else None,
    )


def read_session(path):
    with np.load(path, allow_pickle=False) as a:
        n = len(a["id"])
        if (
            not n
            or len(set(a["id"])) != n
            or a["id"].shape != (n,)
            or int(a["attempts"]) < n
        ):
            raise ValueError("Need unique shot IDs and complete opportunity count")
        data = {}
        for k, width in dict(
            phone=10, reference=10, replay=2, motion=3, truth=2, landing=2
        ).items():
            v = a[k].astype(float)
            if v.shape != (n, width) or np.isinf(v).any():
                raise ValueError("Invalid session " + k)
            data[k] = v
        if not np.isfinite(data["truth"]).all() or (data["truth"][:, 0] < 0).any():
            raise ValueError("Need a spin reference for each paired row")
        return str(a["day"]), int(a["attempts"]), a["id"], data


def eight_inputs(values):
    """The previous Hybrid consumes face minus path, not the absolute face."""
    x = values[:, :8].copy()
    x[:, 7] -= x[:, 5]
    return x


def attribute_inputs(phone, reference, truth, predict):
    """Allocate the paired change over every order of eight replacements.

    Diagnostic only. Hybrid takes absolute face transformed to face-to-path,
    so changing path also recomputes that relative input. Do not interpret
    these mixed states as feasible physical strikes or causal effects.
    """
    from math import comb

    names = (
        "ball_speed",
        "elevation",
        "direction",
        "club_speed",
        "attack",
        "path",
        "dynamic_loft",
        "face",
    )
    a, b = phone[:, :8], reference[:, :8]
    if not len(a):
        return {}
    masks = np.arange(256)
    bits = (masks[:, None] & (1 << np.arange(8))) != 0
    mixes = np.where(bits[:, None, :], b[None, :, :], a[None, :, :])
    out = predict(mixes.reshape(-1, 8)).reshape(256, len(a), 2)
    if not np.isfinite(out).all():
        raise ValueError("Missing replacement prediction")
    mae = (
        errors(out.reshape(-1, 2), np.tile(truth, (256, 1)))
        .reshape(256, len(a), 2)
        .mean(1)
    )
    report = {}
    for i, name in enumerate(names):
        before = masks[~bits[:, i]]
        delta = mae[before] - mae[before + (1 << i)]
        weights = np.array([1 / (8 * comb(7, int(k))) for k in bits[before].sum(1)])
        report[name] = dict(
            alone=mae[1 << i].tolist(), average_reduction=(weights @ delta).tolist()
        )
    return report


def previous_model(phone, reference, truth, check, extra=None):
    from spin_transfer import Hybrid, simulated

    x, y, _ = simulated(217500, 74101)
    fitted = Hybrid().fit(x, y)

    def predict(values):
        x = eight_inputs(values)
        valid = (
            np.isfinite(x).all(1) & (x[:, 0] > 0) & (x[:, 3] > 0) & (abs(x[:, 1]) < 90)
        )
        p = np.full((len(x), 2), np.nan)
        if valid.any():
            p[valid] = fitted.predict(x[valid])
        return p

    both = predict(reference)
    p = predict(phone)
    common = np.isfinite(both).all(1) & np.isfinite(p).all(1)
    report = dict(
        phone=score(p, truth),
        reference=score(both, truth),
        common_phone=score(p[common], truth[common]),
        common_reference=score(both[common], truth[common]),
        simulated=score(predict(check[0]), check[1]),
    )
    report["replacements"] = attribute_inputs(
        phone[common], reference[common], truth[common], predict
    )
    if extra is not None:
        with np.load(extra, allow_pickle=False) as rows:
            report["archive"] = score(fitted.predict(rows["x"]), rows["y"])
    return p, report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for k in ("history", "session", "pilot", "output"):
        parser.add_argument(k, type=Path)
    parser.add_argument("--split", choices=["dev", "test"], default="dev")
    parser.add_argument(
        "--hybrid", action="store_true", help="Fit the prior eight-input benchmark"
    )
    parser.add_argument(
        "--archive",
        type=Path,
        help="Optional eight-input reference archive for --hybrid",
    )
    args = parser.parse_args()
    if args.archive and not args.hybrid:
        parser.error("--archive requires --hybrid")
    day, attempts, ids, data = read_session(args.session)
    dates, x, y = contact_history(args.history, day)
    corpora = pilot(args.pilot, ["train", args.split])
    landing = data.pop("landing")
    stats, direct, controls = experiment(
        (x, y), corpora["train"], check=corpora[args.split], **data
    )
    if args.hybrid:
        direct["hybrid"], stats["hybrid"] = previous_model(
            data["phone"],
            data["reference"],
            data["truth"],
            corpora[args.split],
            args.archive,
        )
        stats["phone"]["hybrid"] = stats["hybrid"]["phone"]
        for key in ("launch", "replay"):
            stats["vs_" + key]["hybrid"] = paired(
                direct["hybrid"],
                direct["real_launch" if key == "launch" else "replay"],
                data["truth"],
            )
    landings = spin_flights(data["phone"][:, :3], {**direct, **controls})
    full = spin_flights(data["reference"][:, :3], {"all_measured": data["truth"]})
    landings.update(full)
    complete = np.isfinite(np.c_[data["reference"], data["phone"]]).all(1)
    stats["complete_flight"] = {
        k: landing_scores(v[complete], landing[complete])
        for k, v in landings.items()
        if k != "legacy_motion"
    }
    stats.update(
        attempts=attempts,
        matched=len(ids),
        history=len(x),
        days=len(np.unique(dates)),
        simulation_split=args.split,
        by_date=date_holdout(dates, x, y),
        flight={k: landing_scores(v, landing) for k, v in landings.items()},
    )
    args.output.mkdir(mode=0o700)
    (args.output / "summary.json").write_text(
        json.dumps(stats, allow_nan=False, indent=2) + "\n"
    )
    np.savez(args.output / "spin.npz", id=ids, **direct, **controls)
    np.savez(args.output / "landing.npz", id=ids, **landings)


if __name__ == "__main__":
    main()
