"""Blind camera registration protocol. Prepare, freeze, then score once."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from collections import Counter
from pathlib import Path

import numpy as np

from vision.measurement_splits import check
from vision.tee_registration import digest, fit, predict
from vision.tee_study import ROLES, VIEWS, engine, save


def read(path):
    return json.loads(path.read_text())


def verify_design(rows):
    clubs = engine(None)
    if len(rows) != len(clubs) * sum(ROLES.values()):
        raise ValueError("Incomplete cohort")
    counts = Counter((r["club"], r["split"]) for r in rows)
    for club in clubs:
        for role, n in ROLES.items():
            if counts[club, role] != n:
                raise ValueError("Incorrect club or assignment count")
            h = {r["teeMM"] for r in rows if r["club"] == club and r["split"] == role}
            if 0 not in h or len(h) < 2:
                raise ValueError("Each club requires deck and tee")
    for role in ("train", "test"):
        if {r["teeMM"] for r in rows if r["split"] == role} != set(range(103)):
            raise ValueError("Missing a clearance")
    for key in ("id", "seed"):
        if len({r[key] for r in rows}) != len(rows):
            raise ValueError(f"Repeated {key}")


def prepare(root):
    records = read(root / "keys/allocation.json")
    verify_design(records)
    lookup = {r["id"]: r for r in records}
    index = []
    # Work out of the custodian's mixed capture archives. Downstream fit and
    # test loaders only see the appropriate deinterleaved pixels' measurements.
    by_role = {k: {} for k in ROLES}
    for i in range(39):
        name = f"club{i:02d}.npz"
        with np.load(root / "measurements" / name, allow_pickle=False) as z:
            if str(z["source"]) != digest(root / "captures" / name):
                raise ValueError("Capture bytes differ from measured source")
            ids, values, hashes = z["ids"], z["values"], z["asset_hashes"]
            if values.shape[:3] != (22, 2, 3) or not np.isfinite(values).all():
                raise ValueError("Incomplete measurements")
            for row_id, pair, streams in zip(ids, values, hashes, strict=True):
                item = lookup.pop(str(row_id))
                by_role[item["split"]][item["id"]] = pair
                for variant, asset in zip(("strike", "practice"), streams, strict=True):
                    for view, h in zip(VIEWS, asset, strict=True):
                        index.append(
                            dict(
                                modality="rendered",
                                dataset="bag-camera",
                                version="1",
                                event_id=item["id"],
                                family_id=item["id"],
                                view=view,
                                seed=item["seed"],
                                split=item["split"],
                                variant=variant,
                                asset_sha256=str(h),
                            )
                        )
    if lookup:
        raise ValueError("Unaccounted families")
    result = check(index, check_holdout=True, three_views=True, require_hashes=True)
    save(root / "audit" / "streams.json", index)
    save(root / "audit" / "preflight.json", result)
    paths = {}
    for role, r in by_role.items():
        ids = sorted(r)
        path = root / role / "features.npz"
        path.parent.mkdir(exist_ok=True)
        with path.open("xb") as f:
            np.savez(f, ids=np.array(ids), values=np.stack([r[k] for k in ids]))
        paths[role] = digest(path)
    save(root / "audit" / "features.json", paths)


def code():
    return {
        k: digest(Path(__file__).with_name(k + ".py"))
        for k in ("tee_registration", "tee_study", "tee_score", "tee_capture")
    }


def freeze(root):
    path = root / "train/features.npz"
    hashes = read(root / "audit/features.json")
    if hashes["train"] != digest(path):
        raise ValueError("Changed training set")
    target = root / "candidate.npz"
    with np.load(path, allow_pickle=False) as z:
        if len(z["ids"]) != 624:
            raise ValueError("Incomplete training panel")
        model = fit(z["values"])
    with target.open("xb") as f:
        np.savez(f, **model)
    save(
        root / "audit/frozen.json",
        dict(
            model=digest(target),
            features=hashes,
            source=code(),
            allocation=digest(root / "keys/allocation.json"),
            threshold=0,
            outcome="A positive is a registered strike. Report misses and practice-pass false triggers separately.",
        ),
    )


def stats(labels, pred):
    def summary(x):
        return dict(
            attempts=x[:, 0].size,
            registered=int(x[:, 0].sum()),
            missed=int((~x[:, 0]).sum()),
            practice_false=int(x[:, 1].sum()),
        )

    rows = {}
    for field in ("club", "height"):
        groups = {}
        for i, r in enumerate(labels):
            h = r["teeMM"]
            band = (
                "ground"
                if h == 0
                else "1-34"
                if h <= 34
                else "35-68"
                if h <= 68
                else "69-102"
            )
            key = r["club"] if field == "club" else band
            groups.setdefault(key, []).append(i)
        rows[field] = {
            k: dict(
                total=summary(pred[ix]),
                **{v: summary(pred[ix, :, j]) for j, v in enumerate(VIEWS)},
            )
            for k, ix in groups.items()
        }
    return dict(
        families=len(labels),
        total=summary(pred),
        views={v: summary(pred[:, :, i]) for i, v in enumerate(VIEWS)},
        **rows,
    )


def evaluate(root, role):
    frozen = read(root / "audit/frozen.json")
    path = root / role / "features.npz"
    weights = root / "candidate.npz"
    if (
        frozen["model"] != digest(weights)
        or frozen["source"] != code()
        or frozen["features"][role] != digest(path)
        or frozen["allocation"] != digest(root / "keys/allocation.json")
    ):
        raise ValueError("Frozen inputs or scoring procedure changed")
    out = root / role / "predictions.npz"
    if out.exists():
        raise FileExistsError("Already evaluated")
    with (
        np.load(path, allow_pickle=False) as z,
        np.load(weights, allow_pickle=False) as model,
    ):
        ids, values = z["ids"], z["values"]
        # Flatten and shuffle. The predictor never receives the pair ordering.
        x = values.reshape(-1, values.shape[-1])
        order = np.random.default_rng(4298).permutation(len(x))
        decisions = np.empty(len(x), bool)
        decisions[order] = predict(model, x[order])
        pred = decisions.reshape(values.shape[:3])
    with out.open("xb") as f:
        np.savez(f, ids=ids, decisions=pred)
    fingerprint = digest(out)
    assignments = {
        r["id"]: r for r in read(root / "keys/allocation.json") if r["split"] == role
    }
    if set(ids) != set(assignments) or len(ids) != len(assignments):
        raise ValueError("Wrong assignment")
    scores = stats([assignments[k] for k in ids], pred)
    scores.update(model=frozen["model"], predictions=fingerprint, split=role)
    save(root / role / "result.json", scores)
    print(role, scores["total"])


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("command", choices=("prepare", "freeze", "dev", "test"))
    a = p.parse_args()
    if a.command == "prepare":
        prepare(a.root)
    elif a.command == "freeze":
        freeze(a.root)
    else:
        evaluate(a.root, a.command)


if __name__ == "__main__":
    main()
