"""Score synthetic club tracks and the native impact solver, without camera detection."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import io
import json
import subprocess
from pathlib import Path

import numpy as np
import torch

from flight import simulate
from vision.curriculum import BAG, KINDS
from vision.models.experimental.club_study import (
    load_club,
    predict,
    validate_short_game,
)
from vision.models.experimental.delivery import CENTER, SCALE, DeliveryNet, tracks
from vision.paired_impact import generate, pairs


def label(club):
    if club in ("Driver", "PW"):
        return club
    if club.endswith("°"):
        loft = int(club[:-1])
        head = (
            "PW" if loft <= 48 else "GW" if loft <= 52 else "SW" if loft <= 56 else "LW"
        )
        return f"{head} {club}"
    return club[:-1] + {"H": " hybrid", "W": " wood", "i": " iron"}[club[-1]]


def groups(batch, reference):
    club = batch["club"]
    kind = batch["kind"]
    yield "all", np.ones(len(club), dtype=bool)
    for key in BAG:
        yield key, club == key
    for key in KINDS:
        yield key, kind == key
    for name, family in (
        ("driver", club == "Driver"),
        (
            "woods",
            np.isin(club, [k for k, spec in BAG.items() if spec.family == "wood"]),
        ),
    ):
        for sign, mask in (("ground", batch["tee"] == 0), ("tee", batch["tee"] > 0)):
            yield name + "-" + sign, family & mask
    for low, high in [(0, 0.02), (0.02, 0.04), (0.04, 0.06), (0.06, 0.071)]:
        yield (
            f"driver-{int(low * 1000)}mm",
            (club == "Driver") & (batch["tee"] >= low) & (batch["tee"] < high),
        )
    for distance in (5, 10, 15, 20, 30, 40):
        yield (
            f"chip-{distance}yd",
            (kind == "chip") & (np.abs(reference - distance) < 2.5),
        )


def audit(net, x, actual, batch, solver, reference):
    pred = predict(net, x)
    speed, path, attack = (pred[:, :3] * SCALE + CENTER).T
    error = pred[:, 3] * SCALE[0]
    count = x[:, :, 8].sum(1).int().numpy()
    inputs = zip(
        map(label, batch["club"]),
        speed,
        path,
        attack,
        error,
        count,
        *batch["practice"][:, 1:3].T,
    )
    lines = "".join("|".join(map(str, row)) + "\n" for row in inputs)
    output = subprocess.run(
        [solver.resolve()], input=lines, text=True, check=True, capture_output=True
    )
    launches = np.loadtxt(io.StringIO(output.stdout))
    ok = np.isfinite(launches).all(axis=1)
    delta = np.abs(speed - actual[:, 0])
    carry_error = np.full(len(x), np.inf)
    carry_error[ok] = np.abs(simulate(launches[ok])[:, 0] - reference[ok])
    passed = (
        np.all(
            np.abs(launches[:, :3] - batch["regulation"][:, :3]) <= [3, 1.5, 1.5],
            axis=1,
        )
        & ok
    )
    results = {}
    for name, mask in groups(batch, reference):
        if not mask.any():
            raise ValueError(f"Empty audit group {name}")
        results[name] = dict(
            attempts=int(mask.sum()),
            club_speed_mae=round(float(delta[mask].mean()), 3),
            club_within3=int((mask & (delta <= 3)).sum()),
            unscored=int((mask & ~ok).sum()),
            launch_pass=int((mask & passed).sum()),
            carry_within3=int((mask & (carry_error <= 3)).sum()),
            carry_within10=int((mask & (carry_error <= 10)).sum()),
        )
    return results


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("solver", type=Path)
    parser.add_argument("--incumbent", type=Path)
    parser.add_argument("--incumbent-solver", type=Path)
    args = parser.parse_args()
    if bool(args.incumbent) != bool(args.incumbent_solver):
        parser.error("Compare both weights and the corresponding native scoring rules")
    torch.set_num_threads(3)
    seed = 72104
    batch = generate(43500, seed, extended=True, short_game=True)
    validate_short_game(batch)
    actual = pairs(batch, True)[-1]
    x = torch.from_numpy(tracks(actual, seed + 100, batch=batch))
    reference = simulate(batch["regulation"])[:, 0]
    inputs = (x, actual, batch)
    results = {
        "seed": seed,
        "selected": audit(load_club(args.folder), *inputs, args.solver, reference),
    }
    if args.incumbent:
        old = DeliveryNet("tcn")
        old.load_state_dict(torch.load(args.incumbent, weights_only=True))
        results["incumbent"] = audit(
            old.eval(), *inputs, args.incumbent_solver, reference
        )
    print(json.dumps(results, indent=2))
