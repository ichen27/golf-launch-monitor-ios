"""Paired inference with frozen tracks. No benchmark references enter this module."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
import time
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np

from vision.benchmark_run import INDEX, locked
from vision.scene import Camera
from vision.trajectory_fit import fit


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def freeze(root, seeds):
    from vision.temporal_train import RUNS

    models = {
        f"{kind}-{n}-{seed}": sha(root / f"{kind}-{n}-{seed}.pt")
        for seed in seeds
        for kind, n in RUNS
    }
    sources = {p.name: sha(p) for p in Path(__file__).parent.glob("temporal*.py")}
    sources["trajectory_fit.py"] = sha(Path(__file__).with_name("trajectory_fit.py"))
    return dict(models=models, sources=sources)


def windows(record):
    from vision.temporal_models import WIDTH, batch

    # Include every point. Overlapping predictions are averaged without labels.
    n = len(record["track"])
    last = max(0, n - WIDTH)
    starts = sorted({*range(0, last + 1, 4), last})
    ix = [np.arange(i, min(n, i + WIDTH)) for i in starts]
    ids = np.concatenate(ix)
    meta = np.float32(record["features"])[ids]
    z = np.float32(record["embedding"])[ids]
    x, i, j = batch(meta, z, np.array([len(a) for a in ix]))
    return x, i, j, ids


def corrections(net, records):
    import torch

    inputs = [windows(r) if r["track"] else None for r in records]
    xs = [a[0] for a in inputs if a is not None]
    if not xs:
        return [None] * len(inputs)
    with torch.no_grad():
        y = net(torch.from_numpy(np.concatenate(xs)))[:, :, :3].numpy() * 0.25
    result = []
    offset = 0
    for a in inputs:
        if a is None:
            result.append(None)
            continue
        x, i, j, ids = a
        delta = np.zeros((ids.max() + 1, 3))
        np.add.at(delta, ids, y[offset + i, j])
        result.append((delta / np.bincount(ids)[:, None]).clip(-1, 1))
        offset += len(x)
    return result


def solve(job):
    setup, origin, track, delta, foam = job
    if not track:
        return None
    config = dict(setup["camera"])
    for k in ["eye", "aim"]:
        config[k] = np.array(config[k])
    points = np.array(track, dtype=float)
    if delta is not None:
        points[:, 1:4] += delta
    est = fit(
        Camera(**config),
        np.array(origin),
        points,
        foam_grams=setup["grams"] if foam and setup["grams"] < 15 else None,
    )
    return est[:3] if est else None


def load_models(root, manifest):
    import torch

    from vision.temporal_models import Head

    nets = {"original": None, "baseline": None}
    for name, digest in manifest["models"].items():
        path = root / f"{name}.pt"
        if sha(path) != digest:
            raise ValueError("Checkpoint has changed")
        checkpoint = torch.load(path, map_location="cpu", weights_only=True)
        net = Head(checkpoint["kind"])
        net.load_state_dict(checkpoint["state"])
        nets[name] = net.eval()
    return nets


def records(root, split, lock, stream=None):
    if stream is None:
        files = sorted((root / split).glob("*.json"))
    else:
        ids = locked(stream, lock["inputs_sha256"])
        files = [root / split / f"{uid}.json" for uid in sorted(ids)]
    if len(files) != lock["count"]:
        raise ValueError("Incomplete front end")
    for file in files:
        if stream is not None:
            deadline = time.monotonic() + 180
            while not file.exists():
                if time.monotonic() > deadline:
                    raise TimeoutError(file.name)
                time.sleep(0.25)
        r = json.loads(file.read_text())
        if r["manifest"] != lock["inputs_sha256"] or r["uid"] != file.stem:
            raise ValueError("Wrong split")
        yield r


def predict(root, split, frozen, out, workers, stream=None):
    import torch

    torch.set_num_threads(3)
    manifest = json.loads(frozen.read_text())
    for name, digest in manifest["sources"].items():
        if sha(Path(__file__).with_name(name)) != digest:
            raise ValueError(f"Changed method: {name}")
    nets = load_models(root, manifest)
    lock = json.loads((INDEX / f"{split}-lock.json").read_text())
    results = {k: {} for k in nets}
    out.mkdir(parents=True, exist_ok=False)
    start = time.monotonic()
    rows = records(root, split, lock, stream)
    with ProcessPoolExecutor(workers) as pool:
        for first in range(0, lock["count"], 40):
            group = [next(rows) for _ in range(min(40, lock["count"] - first))]
            jobs = []
            for name, net in nets.items():
                ds = corrections(net, group) if net is not None else [None] * len(group)
                for r, d in zip(group, ds, strict=True):
                    jobs.append(
                        (r["setup"], r["origin"], r["track"], d, name != "original")
                    )
            estimates = iter(pool.map(solve, jobs, chunksize=8))
            for name in nets:
                for r in group:
                    results[name][r["uid"]] = next(estimates)
            print(first + len(group), round(time.monotonic() - start, 1), flush=True)
    for name, values in results.items():
        report = dict(
            inputs_sha256=lock["inputs_sha256"],
            freeze_sha256=sha(frozen),
            model=name,
            predictions=values,
        )
        (out / f"{name}.json").write_text(json.dumps(report, allow_nan=False) + "\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("action", choices=["freeze", "dev", "test"])
    p.add_argument("frozen", type=Path)
    p.add_argument("--out", type=Path)
    p.add_argument("--seeds", type=int, nargs="+", default=[417, 819])
    p.add_argument("--workers", type=int, default=5)
    p.add_argument(
        "--stream", type=Path, help="Wait for the cache in benchmark manifest order"
    )
    a = p.parse_args()
    if a.action == "freeze":
        with a.frozen.open("x") as f:
            json.dump(freeze(a.root, a.seeds), f, sort_keys=True, indent=2)
            f.write("\n")
    else:
        if not a.out:
            p.error("Provide a new --out directory")
        predict(a.root, a.action, a.frozen, a.out, a.workers, a.stream)
