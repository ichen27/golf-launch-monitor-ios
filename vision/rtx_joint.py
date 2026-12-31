"""Shared ball/clubhead localization for 192 px RGB golf-camera bursts.

The encoder sees only the current frame and the difference from address.
World coordinates are used by the training and development labeler only.
This recipe does not access the retired test videos, labels or predictions.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import time
from pathlib import Path

import numpy as np

from vision.measurement_splits import check
from vision.rtx_ball import FRAMES, targets
from vision.rtx_data import COUNTS, VIEWS, clips, labels
from vision.temporal_stream import checksum, read, write

SEED = 93174
EPOCHS = 6
SIDE = 96
GRID = 24
THRESHOLD = 0.5
HEADS = ("ball", "club")


def audit(root):
    """Bind both sides of the split to the archived, already-screened exposure roster."""
    frozen = read(root / "frozen.json")["assets"]
    for name in ("assets", "supplement", "verified-full", "targets"):
        name = f"protocol/{name}.json"
        if checksum(root / name) != frozen[name]:
            raise ValueError("Changed camera protocol")
    main = read(root / "protocol/assets.json")
    supplement = read(root / "protocol/supplement.json")
    report = read(root / "protocol/verified-full.json")
    for key, info in (
        (
            "main",
            check(main, three_views=True, check_holdout=True, require_hashes=True),
        ),
        ("combined", check(main + supplement, require_hashes=True)),
    ):
        if info["manifest_sha256"] != report[key]["manifest_sha256"]:
            raise ValueError("Unexpected exposure history")
    for split in ("train", "dev"):
        for i in range(39):
            key = f"{split}/club{i:02d}"
            if (
                checksum(root / "video" / (key + ".json"))
                != report["files"][key]["receipt"]
            ):
                raise ValueError("Unverified video bundle")
    return report["main"]["manifest_sha256"]


def points(shot, view):
    """Two [x, y, valid] labels per pose. Validity is geometric, not a segmentation."""
    ball = targets(shot, view)
    c = shot["cameras"][view]
    head = np.array([f["head"] for f in shot["frames"]])
    local = (head - c["eye"]) @ np.asarray(c["matrix"]).T
    uv = (local[:, :2] * [1, -1]) * c["focal"] / np.maximum(local[:, 2:], 1e-6) + 95.5
    out = np.zeros((len(head), 2, 3), dtype=np.float32)
    for i in FRAMES:
        if ball[i][1] is not None:
            out[i, 0] = [*ball[i][1][:2], 1]
        if i >= 11 and local[i, 2] > 0 and np.max(np.abs(uv[i] - 95.5)) <= 95.5:
            out[i, 1] = [*uv[i], 1]
    return out


def select(y, rng):
    # Address, an empty or off-center frame, each side of the pass and one
    # visible departure when available. Development always uses every pose.
    post = np.flatnonzero(y[19:, 0, 2]) + 19
    return [
        0,
        int(rng.choice([4, 11, 12, 25, 26])),
        int(rng.integers(13, 17)),
        int(rng.integers(17, 20)),
        int(rng.integers(20, 25)),
        int(rng.choice(post)) if len(post) else 18,
    ]


def samples(root, split):
    import cv2

    if split not in ("train", "dev"):
        raise ValueError("Only training and development inputs are allowed")
    truth = labels(root, split)
    rng = np.random.default_rng(SEED)
    rows = COUNTS[split] * len(VIEWS) * (6 if split == "train" else len(FRAMES))
    x = np.empty((rows, 6, SIDE, SIDE), dtype=np.uint8)
    y = np.empty((rows, 2, 3), dtype=np.float32)
    views = np.empty(rows, dtype=np.int8)
    pos = 0
    for event, view, rgb in clips(root, split):
        label = points(truth[event]["shot"], view)
        idx = select(label, rng) if split == "train" else FRAMES
        ims = rgb[list(idx)]
        half = cv2.resize(
            ims.reshape(-1, 192, 3),
            (SIDE, SIDE * len(idx)),
            interpolation=cv2.INTER_AREA,
        )
        half = half.reshape(len(idx), SIDE, SIDE, 3).transpose(0, 3, 1, 2)
        window = slice(pos, pos + len(idx))
        x[window, :3] = half
        x[window, 3:] = half[0]
        y[window] = label[list(idx)]
        views[window] = VIEWS.index(view)
        pos += len(idx)
    if pos != rows:
        raise ValueError("Unexpected sample count")
    return x, y, views


def network():
    import torch
    from torch import nn

    from vision.models.active.ball import block

    class Joint(nn.Module):
        def __init__(self):
            super().__init__()
            self.encoder = nn.Sequential(
                block(6, 16, 2),
                block(16, 24, 2),
                block(24, 32),
                block(32, 40),
                block(40, 40),
            )

            def head():
                return nn.Sequential(block(40, 24), nn.Conv2d(24, 3, 1))

            self.ball = head()
            self.club = head()

        def forward(self, x):
            x = x.float() / 255.0 - 0.5
            features = self.encoder(torch.cat((x[:, :3], x[:, :3] - x[:, 3:]), dim=1))
            return torch.cat((self.ball(features), self.club(features)), dim=1)

    return Joint()


def objective(pred, points, grid):
    from torch.nn import functional as F

    p = pred.reshape(-1, 2, 3, GRID, GRID)
    delta = points[:, :, :2, None, None] - grid
    dist = (delta**2).sum(2)
    valid = points[:, :, 2, None, None] > 0
    pos = (dist <= 42) & valid
    neg = (dist >= 100) | ~valid
    logits = p[:, :, 0]
    target = pos.float()
    loss = F.binary_cross_entropy_with_logits(logits, target, reduction="none")
    focal = loss * (target - logits.sigmoid()).square() * (pos | neg)
    offset = F.smooth_l1_loss(p[:, :, 1:], delta / 8, reduction="none", beta=0.1).sum(2)
    # Normalize by head so a visible ball cannot dominate the rarer club targets.
    return (
        (focal + 1.5 * offset * target).sum((0, 2, 3))
        / target.sum((0, 2, 3)).clamp(min=1)
    ).mean()


def fit(root, dest, device):
    from vision.scene_policy import deprecated

    deprecated("rtx_joint.fit")


def _fit_archived(root, dest, device):
    import torch

    torch.manual_seed(SEED)
    rng = np.random.default_rng(SEED)
    x, y, _ = samples(root, "train")
    count = len(y)
    print("Training frames", count, "visible by head", y[:, :, 2].sum(0), flush=True)
    x, y = map(torch.from_numpy, (x, y))
    net = network().to(device)
    optimizer = torch.optim.AdamW(net.parameters(), lr=0.003)
    schedule = torch.optim.lr_scheduler.CosineAnnealingLR(
        optimizer, EPOCHS, eta_min=0.0002
    )
    coords = torch.arange(GRID, dtype=torch.float32, device=device) * 8 + 3.5
    grid = torch.stack(torch.meshgrid(coords, coords, indexing="xy"))
    losses = []
    start = time.monotonic()
    for epoch in range(EPOCHS):
        loss_sum = torch.zeros((), device=device)
        for rows in np.array_split(rng.permutation(count), (count + 127) // 128):
            optimizer.zero_grad(set_to_none=True)
            loss = objective(net(x[rows].to(device)), y[rows].to(device), grid)
            loss.backward()
            optimizer.step()
            loss_sum += loss.detach() * len(rows)
        schedule.step()
        value = float(loss_sum.item() / count)
        if not np.isfinite(value):
            raise ValueError("Invalid joint objective")
        losses.append(value)
        print(
            "Epoch",
            epoch + 1,
            "loss",
            round(value, 4),
            "seconds",
            round(time.monotonic() - start, 2),
            flush=True,
        )
    net = net.eval().cpu()
    torch.save(net.state_dict(), dest / "joint.pt")
    return dict(
        frames=count,
        epochs=EPOCHS,
        seed=SEED,
        loss=losses,
        weights=checksum(dest / "joint.pt"),
        threshold=THRESHOLD,
    )


def decode(output):
    """The highest scoring cell for each head proposes a sub-cell offset."""
    if output.shape[1:] != (6, GRID, GRID) or not np.all(np.isfinite(output)):
        raise ValueError("Invalid joint detector output")
    heat = output.reshape(-1, 2, 3, GRID * GRID)
    idx = heat[:, :, 0, :].argmax(-1)
    selected = np.take_along_axis(heat, idx[:, :, None, None], axis=3)[:, :, :, 0]
    xy = np.stack((idx % GRID, idx // GRID), axis=2) * 8 + 3.5 + 8 * selected[:, :, 1:]
    confidence = 1 / (1 + np.exp(-np.clip(selected[:, :, 0], -60, 60)))
    confidence[np.max(np.abs(xy - 95.5), axis=2) > 95.5] = 0
    return xy, confidence


def report(target, xy, confidence):
    visible = target[:, 2] > 0
    found = confidence >= THRESHOLD
    kept = visible & found
    errors = np.linalg.norm(target[kept, :2] - xy[kept], axis=1)
    return dict(
        eligible=int(visible.sum()),
        read=int(kept.sum()),
        within_5px=int((errors <= 5).sum()),
        mae_px=float(errors.mean()) if len(errors) else None,
        excluded=int((~visible).sum()),
        on_excluded=int((found & ~visible).sum()),
    )


def load(dest):
    import torch

    data = read(dest / "training.json")
    if data["weights"] != checksum(dest / "joint.pt"):
        raise ValueError("Changed joint checkpoint")
    net = network()
    net.load_state_dict(
        torch.load(dest / "joint.pt", map_location="cpu", weights_only=True)
    )
    return net.eval()


def evaluate(root, dest, device):
    import torch

    x, y, views = samples(root, "dev")
    model = load(dest).to(device)
    with torch.no_grad():
        heat = np.concatenate(
            [
                model(batch.to(device)).cpu().numpy()
                for batch in torch.from_numpy(x).split(128)
            ]
        )
    xy, confidence = decode(heat)
    scores = {}
    for j, v in enumerate(VIEWS):
        rows = views == j
        scores[v] = {
            k: report(y[rows, i], xy[rows, i], confidence[rows, i])
            for i, k in enumerate(HEADS)
        }
    write(dest / "development.json", scores)
    print(scores, flush=True)


def export(dest):
    import coremltools as ct
    import torch

    model = load(dest)
    torch.manual_seed(SEED)
    x = torch.randint(0, 256, (1, 6, SIDE, SIDE)).float()
    native = ct.convert(
        torch.jit.trace(model, x),
        inputs=[ct.TensorType(name="pixels", shape=x.shape)],
        outputs=[ct.TensorType(name="result")],
        minimum_deployment_target=ct.target.iOS14,
        convert_to="neuralnetwork",
        compute_units=ct.ComputeUnit.CPU_ONLY,
    )
    with torch.no_grad():
        for sample in (x, torch.full_like(x, 128)):
            values = native.predict({"pixels": sample.numpy()})["result"]
            np.testing.assert_allclose(values, model(sample).numpy(), atol=0.001)
    with (dest / "joint.bin").open("xb") as f:
        f.write(native.get_spec().SerializeToString())
    print("Core ML parity OK", checksum(dest / "joint.bin"))


def main():
    import cv2
    import torch

    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("dest", type=Path)
    p.add_argument("stage", choices=("train", "dev", "export"))
    args = p.parse_args()
    cv2.setNumThreads(1)
    torch.set_num_threads(2)
    device = "mps" if torch.backends.mps.is_available() else "cpu"
    if args.stage == "train":
        receipt = audit(args.root)
        args.dest.mkdir(parents=True, exist_ok=True)
        if (args.dest / "training.json").exists():
            raise FileExistsError("Training already frozen")
        info = fit(args.root, args.dest, device)
        write(
            args.dest / "training.json", dict(**info, device=device, manifest=receipt)
        )
    elif args.stage == "dev":
        if audit(args.root) != read(args.dest / "training.json")["manifest"]:
            raise ValueError("Different development split")
        evaluate(args.root, args.dest, device)
    else:
        export(args.dest)


if __name__ == "__main__":
    main()
