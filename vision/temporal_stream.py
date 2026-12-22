"""Lossless pose packing and sensor playback. Only decoded RGB goes to the detector."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
from pathlib import Path

import numpy as np

from vision.matched_camera import project
from vision.tee_study import VIEWS


def checksum(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def opaque(family, view):
    return hashlib.sha256(f"raw-{family}-{view}".encode()).hexdigest()[:28]


def read(path):
    return json.loads(path.read_bytes())


def indices(root):
    return {r["event_id"]: r for r in read(root / "keys/inventory.json")}


def write(path, value):
    path.parent.mkdir(exist_ok=True, parents=True)
    with path.open("x") as f:
        json.dump(value, f, sort_keys=True, allow_nan=False)


def pack(root, number):
    """Author a cold, uncut two-attempt stream per station, independent of the fit."""
    name = f"club{number:02d}"
    roster = indices(root)
    source = root / "captures" / (name + ".npz")
    plan = read(root / "plans" / (name + ".json"))["shots"]
    with np.load(source, allow_pickle=False) as data:
        if data["ids"].tolist() != [p["id"] for p in plan]:
            raise ValueError("Incorrect render order")
        pixels = data["pixels"]
    if pixels.shape != (40, 27, 3, 192, 192, 3) or pixels.dtype != np.uint8:
        raise ValueError("Need 40 complete three-view, 27-pose events")
    submissions = []
    for i in range(0, len(plan), 2):
        entry = roster[plan[i]["id"]]
        family = entry["family_id"]
        split = entry["split"]
        actions = read(root / "keys" / split / (family + ".json"))
        if [a["id"] for a in actions] != [p["id"] for p in plan[i : i + 2]]:
            raise ValueError("Mixed families")
        ticks = np.concatenate(
            [np.array(a["ticks"]) + j * 27 for j, a in enumerate(actions)]
        )
        for col, view in enumerate(VIEWS):
            code = opaque(family, view)
            rng = np.random.default_rng(int(code[:16], 16))
            bank = np.ascontiguousarray(pixels[i : i + 2, :, col]).reshape(
                54, 192, 192, 3
            )
            order = rng.permutation(len(bank))
            cover = []
            start = 0
            for j, a in enumerate(actions):
                pose = plan[i + j]
                uv = project(pose["cameras"][view], pose["frames"][0]["ball"])
                # Paired sensitivity test only. No mask parameters or clock hints
                # are exposed to the feature extractor, predictor or time fitter.
                radius = int(rng.choice([2, 4, 8, 12]))
                shift = int(rng.choice([-1, 0, 1]) * round(radius * 0.65))
                cover.append(
                    [
                        round(a["frame"]) + start + shift,
                        *np.rint(uv).astype(int),
                        radius,
                        int(rng.choice([32, 195])),
                        int(rng.choice([-1, 1])),
                    ]
                )
                start += a["frames"]
            sensor = int(rng.integers(2**31))
            dest = root / "streams" / split / (code + ".npz")
            dest.parent.mkdir(parents=True, exist_ok=True)
            with dest.open("xb") as f:
                np.savez(
                    f,
                    bank=bank[order],
                    index=np.argsort(order)[ticks].astype("u1"),
                    sensor=sensor,
                    cover=cover,
                )
            submissions.append(
                dict(
                    file=code,
                    split=split,
                    view=view,
                    family=family,
                    frames=len(ticks),
                    sha256=checksum(dest),
                    events=[
                        dict(
                            id=a["id"],
                            asset_sha256=hashlib.sha256(
                                bank[27 * j : 27 * (j + 1)].tobytes()
                            ).hexdigest(),
                        )
                        for j, a in enumerate(actions)
                    ],
                )
            )
    write(
        root / "receipts" / (name + ".json"),
        dict(source=checksum(source), streams=submissions),
    )


def occlude(frames, spec):
    """Independent moving patch challenge layered on the original RTX frames."""
    mid, x, y, half, value, direction = map(int, spec)
    for t in range(max(0, mid - 2 * half), min(len(frames), mid + 2 * half + 1)):
        cx = x + round(direction * (t - mid) * 31 / half)
        a, b = max(0, cx - 31), min(192, cx + 32)
        c, d = max(0, y - 22), min(192, y + 23)
        if a >= b or c >= d:
            continue
        yy, xx = np.ogrid[c:d, a:b]
        mask = ((xx - cx) / 31) ** 2 + ((yy - y) / 22) ** 2 <= 1
        frames[t, c:d, a:b][mask] = value


def decode(path, stress=False):
    """Expand holds, simulate a brief camera bump and exposure drift. No cuts."""
    with np.load(path, allow_pickle=False) as data:
        bank, idx, seed, covers = (
            data["bank"],
            data["index"],
            int(data["sensor"]),
            data["cover"],
        )
    if (
        bank.shape != (54, 192, 192, 3)
        or bank.dtype != np.uint8
        or idx.ndim != 1
        or idx.max() >= 54
    ):
        raise ValueError("Invalid video dictionary")
    rng = np.random.default_rng(seed)
    gain = float(rng.uniform(0.86, 1.10))
    black = int(rng.integers(-5, 6))
    ramp = np.clip(gain * np.arange(256) + black, 0, 255).astype("u1")
    frames = ramp[bank][idx]
    if stress:
        for cover in covers:
            occlude(frames, cover)
    for _ in range(int(rng.integers(1, 4))):
        start = int(rng.integers(0, len(idx) - 25))
        end = start + int(rng.integers(4, 24))
        u, v = rng.integers(-5, 6, 2)
        # Edge replication avoids wraparound stripes at the camera boundary.
        frames[start:end] = frames[start:end][:, np.clip(np.arange(192) + v, 0, 191)][
            :, :, np.clip(np.arange(192) + u, 0, 191)
        ]
    # A short auto-exposure transient at a random, outcome-independent time.
    first = int(rng.integers(0, len(idx) - 36))
    response = np.clip(np.arange(256) * rng.uniform(0.77, 1.21), 0, 255).astype("u1")
    frames[first : first + 32] = response[frames[first : first + 32]]
    return frames


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("panel", type=int)
    args = parser.parse_args()
    pack(args.root, args.panel)
