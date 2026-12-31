"""Compare small neural launch and spin estimators on frozen Strike detections.

Only reported measurements enter features(). A synthetic driver's spin can be
very small, making the angle unstable. Compare direct angle regression with
regression of the two spin components, and score both on the same dev shots.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import numpy as np

from vision.strike_network import export_network


def features(p, task):
    v, e, a = p["speed_mps"], p["elevation_deg"], p["azimuth_deg"]
    x = [v / 50, e / 25, a / 10]
    if task == "launch":
        return x + p["scale"][1:5] + [min(16, p["positions"]) / 8]
    if task != "spin":
        raise ValueError(task)
    if "club_mps" not in p or "path_deg" not in p:
        raise ValueError("Missing delivery")
    s, path = p["club_mps"], p["path_deg"]
    face = p.get("face_deg", a)
    contact = p.get("lateral_mm", 0)
    return x + [
        s / 40,
        path / 10,
        face / 10,
        (face - path) / 5,
        (a - path) / 5,
        (a - face) / 3,
        contact / 25,
        abs(contact) / 25,
        v / max(s, 5),
        float("face_deg" in p),
        float("lateral_mm" in p),
        p["headCount"] / 5,
        e * s / 1000,
        (a - path) * s / 200,
        p.get("woodProbability", 0.5),
        p.get("imageConfidence", 0),
    ]


def rows_from(path, split):
    rows = [json.loads(line) for line in path.read_text().splitlines()]
    if split not in ("train", "dev"):
        raise ValueError("Expected train or dev")
    base = dict(train=30_100_000, dev=30_200_000)[split]
    seen = set()
    for row in rows:
        ref = row["ref"]
        key = ref["seed"]
        if (
            row["split"] != split
            or row["tilt"] != 58
            or row["shutter"] != 6000
            or not base <= key < base + 40000
            or (split == "train" and not base + 3000 <= key < base + 5000)
            or key in seen
        ):
            raise ValueError("Invalid or duplicate development/training record")
        seen.add(key)
    return [r for r in rows if r["ref"]["panel"] == "core"]


def arrays(rows, task):
    selected = [
        r
        for r in rows
        if "speed_mps" in r["pred"]
        and (("scale" in r["pred"]) if task == "launch" else "club_mps" in r["pred"])
    ]
    x = [features(r["pred"], task) for r in selected]
    if task == "launch":
        y = [[r["ref"]["speed_mps"] - r["pred"]["speed_mps"]] for r in selected]
    else:
        y = [[r["ref"]["spin_rpm"], r["ref"]["axis_deg"]] for r in selected]
    return np.array(x, np.float32), np.array(y, np.float32), selected


def train(x, target, widths, seed):
    from vision.scene_policy import deprecated

    deprecated("strike_delivery.train")


def _train_archived(x, target, widths, seed):
    import torch
    from torch import nn

    torch.manual_seed(seed)
    mu = x.mean(0)
    sd = x.std(0).clip(min=0.03)
    xt = torch.from_numpy((x - mu) / sd)
    yt = torch.as_tensor(target, dtype=torch.float32)
    layers = []
    last = x.shape[1]
    for width in widths:
        layers.extend([nn.Linear(last, width), nn.Tanh()])
        last = width
    layers.append(nn.Linear(last, yt.shape[1]))
    model = nn.Sequential(*layers)
    optimizer = torch.optim.AdamW(model.parameters(), lr=0.016, weight_decay=0.018)
    criterion = nn.SmoothL1Loss(beta=0.13)
    for i in range(300):
        if i == 220:
            optimizer.param_groups[0]["lr"] = 0.004
        optimizer.zero_grad(set_to_none=True)
        loss = criterion(model(xt), yt)
        loss.backward()
        optimizer.step()
    # Bake feature normalization into the first affine layer on export.
    model.eval()
    with torch.no_grad():
        model[0].weight.div_(torch.from_numpy(sd))
        model[0].bias.sub_(model[0].weight @ torch.from_numpy(mu))
    return model


def angle_error(degrees):
    return np.abs((degrees + 180) % 360 - 180)


def summarize(task, pred, actual, rows):
    if task == "launch":
        err = np.abs(actual[:, 0] - pred[:, 0]) / 0.44704
        passes = sum(
            de <= 3
            and all(
                abs(r["pred"][k] - r["ref"][k]) <= 1.5
                for k in ("elevation_deg", "azimuth_deg")
            )
            for de, r in zip(err, rows, strict=True)
        )
        return dict(
            n=len(err),
            mph=float(err.mean()),
            passes=int(passes),
            score=float(err.mean() + 3.0 * (1 - passes / len(err))),
        )
    rpm, axis = pred.T
    driver = np.array([r["ref"]["club"] == "driver" for r in rows])
    error = np.abs(rpm - actual[:, 0])
    angle = angle_error(axis - actual[:, 1])
    # Same bounded support as the app. A rejected guess costs a miss.
    ok = (rpm >= 500) & (rpm <= 13000) & (abs(axis) <= 50)
    vec = rpm * np.exp(1j * np.radians(axis))
    truth = actual[:, 0] * np.exp(1j * np.radians(actual[:, 1]))
    distance = np.abs(vec - truth)

    def mae(x, use=ok):
        return float(x[use].mean()) if use.any() else None

    return dict(
        n=len(ok),
        accepted=int(ok.sum()),
        rpm=mae(error),
        axis=mae(angle),
        driver_axis=mae(angle, ok & driver),
        iron_axis=mae(angle, ok & ~driver),
        vector_rpm=mae(distance),
        score=float(np.where(ok, distance + 15 * angle, 2500).mean()),
    )


def compare(train_rows, dev_rows, task, destination):
    import torch

    x, y, _ = arrays(train_rows, task)
    # Compare spin only where the fallback is actually needed. The optical
    # decision is frozen upstream and identical for every candidate.
    dev = [r for r in dev_rows if task == "launch" or "optical_rpm" not in r["pred"]]
    xd, yd, rows = arrays(dev, task)
    if len(x) < 200 or len(xd) < 30:
        raise ValueError("Insufficient usable strikes")
    entries = []
    if task == "launch":
        base = summarize(task, np.zeros_like(yd), yd, rows)
        entries.append(dict(name="no_delta", **base))
    else:
        previous = np.array(
            [[r["pred"].get("spin_rpm", 0), r["pred"].get("axis_deg", 0)] for r in rows]
        )
        base = summarize(task, previous, yd, rows)
        entries.append(dict(name="strike_fit", **base))
    best = None
    shapes = [(), (16,), (48, 24), (96, 48, 24)]
    for vector in [False, True] if task == "spin" else [False]:
        if vector:
            w = y[:, 0] * np.exp(1j * np.radians(y[:, 1]))
            targets = np.stack([w.real / 4000, w.imag / 600], axis=1)
        else:
            targets = y if task == "launch" else y / [4000, 15]
        for shape in shapes:
            name = "-".join(map(str, shape)) or "linear"
            if task == "spin":
                name += "-vector" if vector else "-direct"
            attempts = []
            models = []
            for seed in (19, 47, 83):
                model = train(x, targets, shape, seed)
                out = model(torch.from_numpy(xd)).detach().numpy()
                if task == "spin":
                    if vector:
                        back, side = out[:, 0] * 4000, out[:, 1] * 600
                        out = np.stack(
                            [np.hypot(back, side), np.degrees(np.arctan2(side, back))],
                            axis=1,
                        )
                    else:
                        out = out * [4000, 15]
                else:
                    out = np.where(abs(out) <= 1.5, out, 0)
                if task == "spin":
                    accepted = (
                        (out[:, 0] >= 500)
                        & (out[:, 0] <= 13000)
                        & (abs(out[:, 1]) <= 50)
                    )
                    out = np.where(accepted[:, None], out, previous)
                attempts.append(dict(seed=seed, **summarize(task, out, yd, rows)))
                models.append(model)
            scores = [a["score"] for a in attempts]
            median = int(np.argsort(scores)[1])
            score = float(np.mean(scores))
            entry = dict(
                name=name,
                params=sum(p.numel() for p in models[0].parameters()),
                mean_score=score,
                seeds=attempts,
                **attempts[median],
            )
            entries.append(entry)
            if best is None or score < best[0]:
                best = (score, models[median], vector, entry)
    score, model, vector, winner = best
    # Simpler unchanged launch wins ties. Select on development only.
    use = score < base["score"] and winner["score"] < base["score"]
    if task == "launch":
        use = use and winner["passes"] >= base["passes"] and winner["mph"] < base["mph"]
    if use:
        network = export_network(model)
        network["encoding"] = "vector" if vector else "direct"
        (destination / f"{task}.json").write_text(json.dumps(network, allow_nan=False))
    return dict(
        training=len(x),
        development=len(xd),
        selected=winner["name"] if use else entries[0]["name"],
        candidates=entries,
    )


def main():
    import torch

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("train", type=Path)
    parser.add_argument("dev", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    torch.set_num_threads(1)
    train_rows = rows_from(args.train, "train")
    dev_rows = rows_from(args.dev, "dev")
    args.out.mkdir(parents=True, exist_ok=False)
    report = {
        task: compare(train_rows, dev_rows, task, args.out)
        for task in ("launch", "spin")
    }
    (args.out / "dev.json").write_text(json.dumps(report, indent=2, allow_nan=False))
    for task, run in report.items():
        print(task, run["selected"], run["training"], run["development"])


if __name__ == "__main__":
    main()
