"""Render the locked v1 design. Keep the render tree away from inference."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

from vision.benchmark_plan import plan
from vision.field_render import render_job


def render(job):
    directory, trial = job
    render_job((directory / f"{trial.seed}.npz", trial.seed, True, None), trial=trial)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("split", choices=["dev", "test"])
    p.add_argument("--workers", type=int, default=4)
    args = p.parse_args()
    key = (args.root / "key").read_text().strip() if args.split == "test" else "example"
    trials = plan(args.split, key)
    directory = args.root / "raw" / args.split
    directory.mkdir(parents=True, exist_ok=False)
    with ProcessPoolExecutor(args.workers) as pool:
        for i, _ in enumerate(
            pool.map(render, [(directory, t) for t in trials], chunksize=4), 1
        ):
            if i % 50 == 0:
                print(i, len(trials), flush=True)
