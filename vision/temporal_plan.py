"""Author continuous, two-attempt camera sequences. Never import from inference."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import secrets
from pathlib import Path

import numpy as np

from vision.engine_video import EngineSwing, club_name
from vision.measurement_splits import check
from vision.omni_contact import _sole
from vision.omni_equipment import club_spec
from vision.omni_pilot import pose_at
from vision.tee_study import VIEWS, base_plan, engine, rig, save

ROLES = dict(train=15, dev=2, test=3)
TICKS = range(-7, 9)


def schedule(names, salt):
    """Two different deliveries stay together across cameras and transforms."""
    if len(set(names)) != 39 or len(names) != 39:
        raise ValueError("Incomplete bag")
    rows = []
    for c, club in enumerate(names):
        for split, count in ROLES.items():

            def token(key):
                return hashlib.sha256(
                    f"continuous-v1/{salt}/{c}/{split}/{key}".encode()
                ).hexdigest()

            rng = np.random.default_rng(int(token("order")[:15], 16))
            heights = [0] + [1 + 34 * b + (13 * c + 7 * b) % 34 for b in range(3)]
            if split == "dev":
                heights = [0, int(rng.integers(1, 103))]
            elif split == "train":
                heights += [0, 0, 1, 35, 102] + [
                    1 + (13 * c + 11 * j) % 102 for j in range(11)
                ]
            actions = [("strike", h) for h in heights]
            actions += [
                (("practice", "whiff")[j % 2], int(rng.choice(heights)))
                for j in range(2 * count - len(actions))
            ]
            rng.shuffle(actions)
            for j, (kind, mm) in enumerate(actions):
                rows.append(
                    dict(
                        club=club,
                        teeMM=mm,
                        kind=kind,
                        split=split,
                        id=token(j)[:24],
                        family=token(f"pair-{j // 2}")[:24],
                        seed=3_000_000_000 + int(token(f"seed-{j}")[:7], 16),
                    )
                )
    if len(set(r["seed"] for r in rows)) != len(rows):
        raise ValueError("Duplicate physical seed")
    for role in ("test", "train"):
        if {
            r["teeMM"] for r in rows if r["split"] == role and r["kind"] == "strike"
        } != set(range(103)):
            raise ValueError("Incomplete tee coverage")
    return rows


def action(row, event, rng):
    """Sample every frame of the pass. Slow placement and waggle use pose holds."""
    if (event["club"], event["teeMM"], event["id"]) != (
        row["club"],
        row["teeMM"],
        row["id"],
    ):
        raise ValueError("Mismatched motion")
    key = club_name(row["club"])
    sole = _sole(key, club_spec(key)["volume_cc"], True, level_driver=True)
    hit = row["kind"] == "strike"
    swing = EngineSwing(event, row["seed"], row["teeMM"] / 1000)
    rest = pose_at(swing, 0)
    if not hit:
        swing.after = swing.velocity.copy()
    phase = float(rng.uniform(-0.48, 0.48))
    sign = float(rng.choice([-1, 1]))
    offset = {
        "strike": [0, 0, 0],
        "practice": [0, sign * rng.uniform(0.125, 0.20), 0.035],
        "whiff": [0, sign * rng.uniform(0.005, 0.035), rng.uniform(0.105, 0.145)],
    }[row["kind"]]
    frames = []
    run = []

    def add(f):
        frames.append(f)
        return len(frames) - 1

    def shift(p, xyz):
        face = np.array(p["face"])
        h = np.array(p["head"]) + xyz
        z = h[2] + (sole @ face[2]).min()
        if z < -0.012:
            h[2] += -0.012 + 0.011 * np.tanh((z + 0.012) / 0.011) - z
        p = dict(p, head=h.tolist())
        if key.endswith("H"):
            p["socket"] = (
                h - 0.010 * face[:, 0] - 0.032 * face[:, 1] + 0.009 * face[:, 2]
            ).tolist()
        return p

    def hold(idx, lo, hi):
        run.extend([idx] * int(rng.integers(lo, hi + 1)))

    # Hide the equipment off the optical axis. Park the ball outside the bay.
    removed = shift(rest, [-8, 0, 2])
    empty = add(dict(removed, ball=[-9.0, 0.0, 1.0]))
    place = [
        add(dict(removed, ball=(swing.origin + [0, 0, h]).tolist()))
        for h in (0.16, 0.077, 0.031)
    ]
    seated = add(removed)
    hold(empty, 22, 62)
    for k in place:
        hold(k, 1, 4)
    settled = len(run)
    hold(seated, 40, 78)
    # Address, a brief waggle over the line of sight and takeaway. The face
    # remains behind the ball, independent of the action that follows.
    gap = rng.uniform(0.009, 0.041)
    sway = rng.uniform(-0.044, 0.044)
    wag = [
        add(shift(rest, [-x, y, z]))
        for x, y, z in [
            (0.42, sway, 0.07),
            (0.22, sway, 0.044),
            (0.096, sway, 0.026),
            (0.04, sway, 0.01),
            (gap, 0, 0.005),
            (gap + 0.025, -sway, 0.022),
        ]
    ]
    for k in wag[:4]:
        hold(k, 2, 6)
    for _ in range(int(rng.integers(1, 4))):
        hold(wag[4], 5, 30)
        hold(wag[5], 3, 13)
    for k in reversed(wag[:5]):
        hold(k, 2, 5)
    hold(seated, 54, 164)
    contact = len(run) - TICKS.start + phase
    for tick in TICKS:
        p = pose_at(swing, (tick - phase) / 240)
        if not hit:
            p = dict(p, ball=rest["ball"], spin=rest["spin"])
        run.append(add(shift(p, offset)))
    hold(empty if hit else seated, 59, 124)
    if not hit:
        for k in reversed(place):
            hold(k, 1, 4)
    hold(empty, 18, 51)
    truth = dict(row, frame=contact, settled=settled, frames=len(run))
    return frames, run, truth


def generate(out):
    names = engine(None)
    salt = secrets.token_hex(32)
    rows = schedule(names, salt)
    save(out / "keys" / "salt.json", salt)
    inventory = [
        dict(
            dataset="continuous",
            version="1",
            family_id=r["family"],
            event_id=r["id"],
            seed=r["seed"],
            split=r["split"],
            modality="rendered",
            view=v,
        )
        for r in rows
        for v in VIEWS
    ]
    save(out / "design.json", check(inventory, check_holdout=True, three_views=True))
    save(out / "keys" / "inventory.json", inventory)
    deliveries = set()
    for c, name in enumerate(names):
        panel = []
        group = sorted(
            [r for r in rows if r["club"] == name], key=lambda r: r["family"]
        )
        events = engine(group)
        for i in range(0, len(group), 2):
            row = group[i]
            rng = np.random.default_rng(row["seed"] + 711)
            cameras = rig(row["seed"])
            light = float(rng.uniform(0.60, 1.35))
            records = []
            for r, event in zip(group[i : i + 2], events[i : i + 2], strict=True):
                delivery = [
                    event["delivery"][k]
                    for k in (
                        "clubSpeed",
                        "path",
                        "attack",
                        "face",
                        "dynamicLoft",
                        "side",
                        "height",
                    )
                ]
                digest = hashlib.sha256(
                    np.array(delivery, dtype="<f8").tobytes()
                ).hexdigest()
                if digest in deliveries:
                    raise ValueError("Repeated delivery")
                deliveries.add(digest)
                f, idx, meta = action(r, event, rng)
                shot = dict(
                    id=r["id"],
                    tee_mm=r["teeMM"],
                    cameras=cameras,
                    light=light,
                    ball=str(rng.choice(["white", "white", "yellow", "orange"])),
                    frames=f,
                )
                # The stage's reset validates the initial height against the tee.
                shot["frames"][0], shot["frames"][4] = f[4], f[0]
                idx = [4 if k == 0 else 0 if k == 4 else k for k in idx]
                panel.append(shot)
                records.append(
                    dict(meta, delivery_sha256=digest, ball=shot["ball"], ticks=idx)
                )
            save(out / "keys" / row["split"] / (row["family"] + ".json"), records)
        plan = base_plan(name, 81_000_000 + c, panel[0]["cameras"]["trail"])
        save(out / "plans" / f"club{c:02d}.json", dict(plan=plan, shots=panel))
        print("Prepared", c + 1, flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    generate(parser.parse_args().out)
