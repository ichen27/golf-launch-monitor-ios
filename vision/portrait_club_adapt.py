"""Adapt the synthetic clubhead network to private, hand-labeled camera clips.

Interleave whole ordered clips across folds. One phone session is exploratory.
Do not treat model selection or adaptation on that session as field validation.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import csv
import hashlib
import json
from pathlib import Path

import cv2
import numpy as np
import torch

from vision.portrait_club import HEIGHT, WIDTH, ClubHead, export, patch
from vision.portrait_club_replay import inputs, replay
from vision.portrait_club_score import camera_point


def labels(path):
    result = {}
    with path.open() as stream:
        for r in csv.DictReader(stream):
            key = r["id"]
            pos = result.setdefault(key, {})
            index = int(r["k"])
            if index in pos or r["extended_visible"] != "1":
                raise ValueError("One visible center per frame required")
            pos[index] = camera_point(r)
    if len(result) < 8 or any(set(p) != set(range(5)) for p in result.values()):
        raise ValueError("Too few complete independent swings")
    return {k: np.array([p[j] for j in range(5)]) for k, p in result.items()}


def partition(keys, fold):
    return [k for i, k in enumerate(sorted(keys)) if i % 4 == fold]


def sample(image, coords, rng):
    # A common transformation across all five frames preserves the time order.
    center = (WIDTH / 4, HEIGHT / 4)
    mat = cv2.getRotationMatrix2D(center, rng.uniform(-9, 9), rng.uniform(0.78, 1.19))
    mat[:, 2] += rng.uniform([-15, -7], [15, 7])
    data = cv2.warpAffine(
        image.transpose(1, 2, 0),
        mat,
        (WIDTH // 2, HEIGHT // 2),
        borderMode=cv2.BORDER_REPLICATE,
    )
    xy = ((coords - 0.5) / 2 @ mat[:, :2].T + mat[:, 2]) * 2 + 0.5
    return data.transpose(2, 0, 1), xy


def adapt(seed, examples, synthetic, out, device):
    torch.manual_seed(982)
    rng = np.random.default_rng(982)
    net = ClubHead()
    net.load_state_dict(
        torch.load(seed / "head.pt", weights_only=True, map_location="cpu")
    )
    net.to(device)
    # Leave batch statistics fixed while adapting appearance filters.
    net.eval()
    optimizer = torch.optim.AdamW(net.parameters(), lr=0.00028)
    yy, xx = torch.meshgrid(
        torch.arange(HEIGHT // 4), torch.arange(WIDTH // 4), indexing="ij"
    )
    grid = (torch.stack((xx, yy), -1).float() * 4 + 0.5).to(device)
    for _ in range(65):
        batch = [sample(*examples[i], rng) for i in rng.integers(0, len(examples), 10)]
        batch.extend(synthetic[i] for i in rng.integers(0, len(synthetic), 10))
        images, positions = zip(*batch)
        data = torch.from_numpy(np.stack(images)).float().to(device)
        points = torch.from_numpy(np.stack(positions)).float().to(device)
        gain = torch.rand(len(batch), 1, 1, 1, device=device) * 0.8 + 0.65
        data = (
            (data - 110) * gain
            + 70
            + torch.rand_like(gain) * 80
            + torch.randn_like(data) * 2
        )
        heat = torch.exp(
            -((points[:, :, None, None] - grid) ** 2).sum(-1) / (2 * 4.5**2)
        )
        p = net(data.clamp(0, 255)).sigmoid()
        loss = ((p - heat) ** 2 * (heat * 8 + p.detach() ** 2 + 0.02)).sum() / len(
            batch
        )
        optimizer.zero_grad()
        loss.backward()
        optimizer.step()
    out.mkdir()
    torch.save(net.cpu().state_dict(), out / "head.pt")
    info = json.loads((seed / "fit.json").read_text())
    info.update(
        sha256=hashlib.sha256((out / "head.pt").read_bytes()).hexdigest(),
        phoneClips=len(examples),
        steps=65,
        adaptSeed=982,
    )
    (out / "fit.json").write_text(json.dumps(info))
    export(out)


def run(seed, train, phone, annotations, binary, out, device):
    cv2.setNumThreads(1)
    torch.set_num_threads(2)
    info = json.loads((seed / "fit.json").read_text())
    if hashlib.sha256((seed / "head.pt").read_bytes()).hexdigest() != info["sha256"]:
        raise ValueError("Unexpected seed checkpoint")
    if "phoneClips" in info or not info.get("trainFamilies"):
        raise ValueError(
            "Require an unadapted checkpoint with separate training families"
        )
    known = set(info["trainFamilies"])
    syn = []
    if train.name != "train":
        raise ValueError("Only mix in training clips")
    for k, m, a in inputs(train / "inputs"):
        answer = json.loads((train / "answers" / (k + ".json")).read_text())
        if answer["family"] not in known:
            raise ValueError("Unrecognized training family")
        crop, origin = patch(a, m["address"])
        targets = np.array([p if p else [-999, -999] for p in answer["centers"]])
        syn.append((crop, targets - origin))
        if len(syn) >= 768:
            break
    targets = labels(annotations)
    bursts = {k: (k, m, image) for k, m, image in inputs(phone)}
    if len(
        {hashlib.sha256(pixels).digest() for _, _, pixels in bursts.values()}
    ) != len(bursts):
        raise ValueError("Duplicate camera burst across IDs")
    clips = {}
    for key in sorted(targets):
        _, m, images = bursts[key]
        crop, origin = patch(images, m["address"])
        clips[key] = (crop, targets[key] - origin)
    out.mkdir(parents=True)
    with (out / "crossfit.jsonl").open("x") as f:
        for fold in range(4):
            test = partition(clips, fold)
            folder = out / str(fold)
            adapt(seed, [clips[k] for k in clips if k not in test], syn, folder, device)
            replay(
                binary,
                folder / "PortraitClub.bin",
                [bursts[k] for k in test],
                folder / "held.jsonl",
            )
            f.write((folder / "held.jsonl").read_text())
            f.flush()
            print("Fold", fold, "complete", flush=True)
        final = out / "final"
        adapt(seed, list(clips.values()), syn, final, device)
        controls = [v for k, v in bursts.items() if k not in clips]
        replay(binary, final / "PortraitClub.bin", controls, final / "controls.jsonl")
        f.write((final / "controls.jsonl").read_text())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("seed", "train", "phone", "annotations", "binary", "out"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--device", default="cpu")
    run(**vars(parser.parse_args()))
