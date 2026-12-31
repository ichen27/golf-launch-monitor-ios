"""Plan independent, paired regulation-ball impact windows for the whole picker."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
import secrets
import subprocess
from collections import Counter
from pathlib import Path

import numpy as np

from vision.engine_video import EngineSwing, club_name
from vision.matched_camera import basis, project
from vision.measurement_splits import check
from vision.omni_contact import _sole
from vision.omni_equipment import club_spec
from vision.omni_pilot import pose_at
from vision.range_views import cameras

ROOT = Path(__file__).resolve().parents[1]
VIEWS = ("behind", "trail", "lead")
SIZE = 192
TICKS = (-5, -2, -1, 0, 1, 2, 3)
ROLES = {"train": 16, "dev": 2, "test": 4}
ENGINE = """
import {labels, bagEvent} from './course/bag_events.mjs';
import {readFileSync} from 'node:fs';
const data=JSON.parse(readFileSync(0,'utf8'));
console.log(JSON.stringify(data===null ? labels : data.map(bagEvent)));
"""


def engine(data):
    out = subprocess.run(
        ["node", "--input-type=module", "-e", ENGINE],
        cwd=ROOT,
        input=json.dumps(data),
        text=True,
        capture_output=True,
    )
    if out.returncode:
        raise ValueError(out.stderr[-600:])
    return json.loads(out.stdout)


def heights(index, role, rng):
    # Every final club has deck, low, middle and high tees. Cycle all integer
    # clearances through the bag, independent of the training random stream.
    if role == "test":
        return [0] + [1 + 34 * b + (index * 13 + 7 * b) % 34 for b in range(3)]
    if role == "dev":
        return [0, int(rng.integers(1, 103))]
    # Three ordinary ground shots, familiar setup and stress endpoints.
    return [0, 0, 0, 1, 35, 102] + [1 + (index * 13 + 11 * i) % 102 for i in range(10)]


def schedule(labels, entropy):
    if len(labels) != 39 or len(set(labels)) != 39:
        raise ValueError("Expected all 39 distinct picker labels")
    rows = []
    for i, label in enumerate(labels):
        for role in ROLES:

            def token(k):
                return hashlib.sha256(
                    f"bag-v1/{entropy}/{i}/{role}/{k}".encode()
                ).hexdigest()

            rng = np.random.default_rng(int(token("height")[:16], 16))
            for j, mm in enumerate(heights(i, role, rng)):
                rows.append(
                    dict(
                        club=label,
                        teeMM=mm,
                        split=role,
                        id=token(j)[:24],
                        seed=2_000_000_000 + int(token(f"seed-{j}")[:7], 16),
                    )
                )
    if len({r["seed"] for r in rows}) != len(rows):
        raise ValueError("Duplicate latent swing")
    for k in ("train", "test"):
        if {r["teeMM"] for r in rows if r["split"] == k} != set(range(103)):
            raise ValueError("Incomplete tee coverage")
    return rows


def rig(seed):
    rng = np.random.default_rng(seed)
    out = {}
    for view, base in cameras().items():
        eye = np.array(base["eye"]) + rng.uniform(
            [-0.12, -0.085, -0.07], [0.12, 0.085, 0.07]
        )
        axis = np.array([0.046, 0.0, 0.065]) + rng.uniform(-0.036, 0.036, 3) - eye
        m = basis(
            np.arctan2(axis[1], axis[0]),
            np.arctan2(axis[2], np.linalg.norm(axis[:2])),
            rng.uniform(-0.022, 0.022),
        )
        out[view] = dict(
            width=SIZE,
            height=SIZE,
            matrix=m.tolist(),
            eye=eye.tolist(),
            focal=float(base["focal"] * rng.uniform(0.94, 1.06)),
        )
    return out


def poses(row, event):
    club = club_name(row["club"])
    if (
        event["club"],
        event["delivery"]["club"],
        event["teeMM"],
        event["id"],
        event["split"],
    ) != (row["club"], row["club"], row["teeMM"], row["id"], row["split"]):
        raise ValueError("Mismatched physical event")
    h = row["teeMM"] / 1000
    swing = EngineSwing(event, row["seed"], h)
    frames = [pose_at(swing, t / 240) for t in TICKS]
    xyz = np.array([r["ball"] for r in frames])
    if not np.allclose(xyz[:4], [0, 0, 0.021335 + h], atol=1e-7) or not np.all(
        np.diff(xyz[3:, 0]) > 0
    ):
        raise ValueError("Ball height or launch inconsistent")
    sole = _sole(club, club_spec(club)["volume_cc"], True, level_driver=True)
    # The free-head impulse has no turf reaction. Limit post-impact sink
    # smoothly for display only. Do not move the contact or change the labels.
    for t, f in zip(TICKS, frames, strict=True):
        z = f["head"][2] + (sole @ np.array(f["face"])[2]).min()
        if t > 0 and z < -0.012:
            f["head"][2] = float(
                f["head"][2] - 0.012 + 0.011 * np.tanh((z + 0.012) / 0.011) - z
            )
        if f["head"][2] + (sole @ np.array(f["face"])[2]).min() < -0.025:
            raise ValueError(f"Excessive soil penetration for {club}")
        if club.endswith("H"):
            # Narrow hybrid head. Keep the shaft physically inside the heel.
            face = np.array(f["face"])
            f["socket"] = (
                np.array(f["head"])
                - 0.010 * face[:, 0]
                - 0.032 * face[:, 1]
                + 0.009 * face[:, 2]
            ).tolist()
    cams = rig(row["seed"])
    labels = {}
    for view, cam in cams.items():
        uv = project(cam, xyz)
        if not ((uv[0] >= 30) & (uv[0] < SIZE - 30)).all():
            raise ValueError("Resting ball outside zone")
        labels[view] = uv.tolist()
    rng = np.random.default_rng(row["seed"] + 1)
    obj = dict(
        id=row["id"],
        tee_mm=row["teeMM"],
        frames=frames,
        cameras=cams,
        light=float(rng.uniform(0.70, 1.25)),
        ball=str(rng.choice(["white", "white", "orange", "yellow"])),
        miss_offset=float(rng.choice([-1, 1]) * rng.uniform(0.11, 0.17)),
    )
    return obj, labels


def base_plan(name, seed, cam):
    key = club_name(name)
    spec = club_spec(key)
    # Reuse one static environment within a club. Every shot resets the tee,
    # ball material, sky intensity, three camera poses and physical motion.
    return dict(
        scene=dict(
            seed=seed,
            environment="range",
            ground="tee-grass",
            disturbance="none",
            lighting=("sun", "low-sun", "overcast")[seed % 3],
            finish="satin",
            ball="white",
            tee_mm=35,
        ),
        club=key,
        tee=0.035,
        camera=cam,
        length=spec["shaft_span_m"],
        equipment=spec,
        lie=dict(variant="original", support_m=0.035),
        venue="photographic-v1",
    )


def save(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("x") as f:
        json.dump(data, f, allow_nan=False, separators=(",", ":"), sort_keys=True)


def generate(out):
    names = engine(None)
    private = out / "keys"
    private.mkdir(parents=True, exist_ok=False)
    entropy = secrets.token_hex(32)
    save(private / "entropy.json", entropy)
    rows = schedule(names, entropy)
    save(private / "allocation.json", rows)
    checks = []
    inputs = set()
    for i, name in enumerate(names):
        group = [r for r in rows if r["club"] == name]
        assert Counter(r["split"] for r in group) == ROLES
        group.sort(key=lambda r: r["id"])
        captures = []
        for row, event in zip(group, engine(group), strict=True):
            incoming = tuple(
                event["delivery"][k]
                for k in (
                    "clubSpeed",
                    "dynamicLoft",
                    "attack",
                    "face",
                    "path",
                    "side",
                    "height",
                )
            )
            if incoming in inputs:
                raise ValueError("Repeated incoming shot")
            inputs.add(incoming)
            shot, uv = poses(row, event)
            captures.append(shot)
            save(
                private / row["split"] / (row["id"] + ".json"), dict(event=event, uv=uv)
            )
            for v in VIEWS:
                checks.append(
                    dict(
                        dataset="bag-camera",
                        version="1",
                        split=row["split"],
                        family_id=row["id"],
                        event_id=row["id"],
                        seed=row["seed"],
                        modality="rendered",
                        view=v,
                    )
                )
        plan = base_plan(name, 72_000_000 + i, captures[0]["cameras"]["trail"])
        save(out / "plans" / f"club{i:02d}.json", dict(plan=plan, shots=captures))
        print("Prepared", i + 1, "of", len(names), flush=True)
    result = check(checks, three_views=True, check_holdout=True)
    save(private / "inventory.json", checks)
    save(out / "design.json", result)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    generate(parser.parse_args().out)
