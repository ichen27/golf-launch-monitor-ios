"""Publish identical, label-free inputs and commit to a separate answer key."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import io
import json
from collections import Counter
from hashlib import sha256
from pathlib import Path
from zipfile import ZipFile, ZipInfo

import numpy as np

from vision.benchmark_plan import plan
from vision.shot_matrix import sample


def save(path, data):
    path.write_text(json.dumps(data, sort_keys=True, allow_nan=False, indent=2) + "\n")
    return sha256(path.read_bytes()).hexdigest()


def unpack(path, t):
    with np.load(path, allow_pickle=False) as raw:
        info = json.loads(str(raw["info"]))
        images, sizes, truth = raw["images"], raw["sizes"], raw["truth"]
    expected = sample(
        t.club, t.kind, t.seed, t.group == "foam", foam_grams=t.foam_grams
    )
    shot = None if t.group == "control" else expected["shot"][:3]
    fields = dict(
        seed=t.seed,
        club=t.club,
        kind=t.kind,
        inside=t.inside,
        cm=t.cm,
        angle=t.angle,
        color=t.color,
        exposure=t.exposure,
        start=-t.lead,
        foam=t.group == "foam",
        miss=t.group == "control",
        grams=expected["grams"],
        empirical=False,
        crop=[0, 0, 960, 540],
    )
    if (
        info.get("private_plate")
        or any(info[k] != v for k, v in fields.items())
        or info["shot"] != (None if shot is None else expected["shot"])
        or not t.lead < len(sizes) <= 33
        or sum(sizes) != len(images)
        or truth.shape != (len(sizes), 5)
        or not np.isfinite(truth).all()
        or np.any(sizes <= 0)
        or not np.all(np.diff(truth[:, 4]) > 0)
    ):
        raise ValueError(f"Invalid trial {path.name}")
    # Images and JPEG frame boundaries only. Never hand raw renderer NPZs to a model.
    buffer = io.BytesIO()
    np.savez(buffer, images=images, sizes=sizes)
    data = buffer.getvalue()
    public = dict(
        camera={
            k: info["camera"][k]
            for k in ("eye", "aim", "width", "height", "focal", "k1", "readout")
        },
        tee_m=info["tee"],
        grams=info["grams"],
        diameter_mm=42.6 if info["foam"] else 42.67,
        exposure_s=info["exposure"],
        fps=240,
        frames=len(sizes),
        sha256=sha256(data).hexdigest(),
    )
    answer = dict(
        group=t.group,
        stratum=t.stratum,
        reference=shot,
        environment="indoor" if t.inside else "outdoor",
        club=t.club,
        kind=t.kind,
        light=info["light"],
        color=t.color,
        grams=info["grams"],
        angle=t.angle,
        cm=t.cm,
        exposure_ms=t.exposure * 1000,
        frames=len(sizes),
    )
    return data, public, answer


def pack(root, split):
    key = (root / "key").read_text().strip() if split == "test" else "example"
    trials = plan(split, key)
    out = root / "packed" / split
    out.mkdir(parents=True, exist_ok=False)
    inputs = {}
    answers = {}
    for j in range(0, len(trials), 400):
        name = f"{split}-{j // 400 + 1}.zip"
        with ZipFile(out / name, "w") as archive:
            for t in trials[j : j + 400]:
                data, public, answer = unpack(root / "raw" / split / f"{t.seed}.npz", t)
                uid = public["sha256"][:24]
                if uid in inputs:
                    raise ValueError("Duplicate clip")
                inputs[uid] = public
                answers[uid] = answer
                archive.writestr(ZipInfo(uid + ".npz"), data)
        print(name, (out / name).stat().st_size, flush=True)
    manifest = save(out / f"{split}-inputs.json", inputs)
    digest = save(root / f"{split}-answers.json", answers)
    summary = {}
    for group in ("core", "stress", "foam", "control"):
        rows = [r for r in answers.values() if r["group"] == group]
        summary[group] = {
            field: dict(Counter(str(r[field]) for r in rows))
            for field in (
                "environment",
                "stratum",
                "kind",
                "club",
                "light",
                "color",
                "grams",
                "frames",
            )
        }
        if group != "control":
            summary[group]["speed_histogram"] = np.histogram(
                [r["reference"][0] for r in rows],
                bins=[0, 15, 30, 60, 100, 130, 150, 205, 240],
            )[0].tolist()
    save(
        out / f"{split}-lock.json",
        dict(
            version="launch-v1",
            split=split,
            count=len(inputs),
            inputs_sha256=manifest,
            answers_sha256=digest,
            coverage=summary,
        ),
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("split", choices=["dev", "test"])
    a = p.parse_args()
    pack(a.root, a.split)
