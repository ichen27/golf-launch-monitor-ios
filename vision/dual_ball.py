"""Fine-tune and apply the paired grayscale detector and precision refiner."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
import tempfile
from itertools import islice
from pathlib import Path

import numpy as np

SHAPE = (16, 192, 464)


def frames_from(path):
    import cv2

    image = cv2.imread(str(path), cv2.IMREAD_GRAYSCALE)
    if image is None or image.shape != (SHAPE[0] * SHAPE[1], SHAPE[2]):
        raise ValueError("Expected a 16-frame 192 by 464 grayscale stack")
    return image.reshape(SHAPE)


class BallReader:
    """Only pixels enter inference, including the reference from each burst."""

    def __init__(self, path, device="cpu"):
        import cv2
        import torch

        from vision.trajectory import DenseBall, PrecisionNet, load_model

        torch.set_num_threads(2)
        cv2.setNumThreads(1)
        root = Path(path)
        self.device = device
        self.dense = load_model(DenseBall(), root / "dense-15.pt", device)
        self.detail = load_model(PrecisionNet(), root / "precision.pt", device)

    def __call__(self, frames):
        return self.batch([frames])[0]

    def batch(self, windows):
        """Predict a short batch. Keep the first-frame reference local to each shot."""
        import cv2
        import torch

        from vision.trajectory_detect import proposals

        windows = np.asarray(windows)
        if (
            windows.dtype != np.uint8
            or windows.ndim != 4
            or windows.shape[1:] != SHAPE
            or not 1 <= len(windows) <= 16
        ):
            raise ValueError(
                "Expected 1–16 bursts of uint8 pixels, 16 x 192 x 464 each"
            )
        n = len(windows)
        with torch.inference_mode():
            images = np.stack(
                [
                    cv2.resize(
                        w.reshape(-1, 464), (232, 16 * 96), interpolation=cv2.INTER_AREA
                    )
                    for w in windows
                ]
            ).reshape(n, 16, 96, 232, 1)
            rgb = torch.from_numpy(images).to(self.device).expand(-1, -1, -1, -1, 3)
            clips = torch.cat([rgb, rgb[:, :1].expand_as(rgb)], dim=-1)
            heat = self.dense(clips.flatten(0, 1)).cpu().numpy()
            out = [[[] for _ in range(16)] for _ in windows]
            crops, positions = [], []
            for j, h in enumerate(heat):
                s, i = divmod(j, 16)
                for x, y, _, p in proposals(h):
                    if p < 0.13:
                        continue
                    u, v = float(np.floor(x) + 0.5), float(np.floor(y) + 0.5)
                    crops.append(pair_patch(windows[s], i, (u, v)))
                    positions.append((s, i, u, v, p))
            if positions:
                x = torch.from_numpy(np.stack(crops)).to(self.device)
                pred, scale = self.detail(x)
                for (s, i, u, v, p), delta, unc in zip(
                    positions,
                    pred.cpu().numpy(),
                    scale.exp().cpu().numpy(),
                    strict=True,
                ):
                    value = np.array([u, v, 12]) + delta
                    out[s][i].append([*value.tolist(), p, *unc.tolist()])
        return out


def pair_patch(frames, i, center):
    import cv2

    pair = np.stack(
        [cv2.getRectSubPix(frames[t], (32, 32), center) for t in (i, 0)], axis=-1
    )
    return np.repeat(pair, 3, axis=-1)


def schedule(pilot, count):
    """The event prefix and whiff schedule are identical for both runs."""
    from vision.dual_data import identifiers

    if count < 1:
        raise ValueError("Need a positive number of training events")
    seen = set()
    result = []
    with (pilot / "train.jsonl").open() as reader:
        for index, record in enumerate(islice(reader, count)):
            row = json.loads(record)
            if row["split"] != "train" or row["family"] in seen:
                raise ValueError("Wrong split or duplicate family")
            seen.add(row["family"])
            for miss in [False, True] if index % 10 == 0 else [False]:
                result.append((identifiers(row, miss), row["family"], miss))
    if len(seen) != count:
        raise ValueError("Incomplete event prefix")
    return result


def samples(frames, dots, seed):
    """Five on-ball samples and two contextual crops. A whiff retains the ball."""
    import cv2

    if dots.shape != (16, 3) or not np.isfinite(dots).all() or (dots[:, 2] <= 0).any():
        raise ValueError("Require finite projected ball centers and diameters")
    x, y, d = dots.T
    margin = d / 2 + 1
    available = (x >= margin) & (x < 464 - margin) & (y >= margin) & (y < 192 - margin)
    # Use an early stationary ball and four later views. The prescribed
    # impact time is jittered, so avoid frames 5 and 6 for the refiner.
    late = np.flatnonzero(available & (np.arange(16) >= 7))
    if not len(late) or not available[0]:
        raise ValueError("Missing usable training ball")
    rng = np.random.default_rng(seed)
    picks = [0, *rng.choice(late, 4, replace=len(late) < 4)]
    dense = []
    detail = []
    small = cv2.resize(
        frames.reshape(-1, 464), (232, 16 * 96), interpolation=cv2.INTER_AREA
    ).reshape(16, 96, 232)
    for j, i in enumerate(picks + [int(rng.integers(4, 10)), int(rng.integers(9, 16))]):
        u, v, size = dots[i]
        if j < 5:
            cx, cy = dots[i, :2] / 2 + rng.integers(-22, 23, size=2)
            a, b = (
                np.floor(
                    dots[i, :2]
                    + rng.normal(0, rng.choice([0.25, 0.5, 1.0, 1.5]), size=2)
                )
                + 0.5
            )
            detail.append(
                (pair_patch(frames, i, (float(a), float(b))), [u - a, v - b, size - 12])
            )
        else:
            cx, cy = dots[0, :2] / 2 if j == 5 else rng.uniform([0, 0], [232, 96])
        left = int(np.clip(round(cx) - 40, 0, 152))
        top = int(np.clip(round(cy) - 40, 0, 16))
        pair = small[[i, 0], top : top + 80, left : left + 80].transpose(1, 2, 0)
        # Retain two grayscale planes until batching to bound peak RAM.
        dense.append((pair, [u - 2 * left, v - 2 * top, size, float(available[i])]))
    return dense, detail


def training_data(root, mode, windows):
    import cv2

    cv2.setNumThreads(1)
    folder = root / mode
    base = folder / "inputs" / "train"
    labels = folder / "answers" / "train"
    n = len(windows)
    dense = (np.empty((7 * n, 80, 80, 2), np.uint8), np.empty((7 * n, 4), np.float32))
    detail = (np.empty((5 * n, 32, 32, 6), np.uint8), np.empty((5 * n, 3), np.float32))
    for i, (key, family, miss) in enumerate(windows):
        label = json.loads((labels / (key + ".json")).read_text())
        if label["family"] != family or label["miss"] is not miss:
            raise ValueError("Training key/answer mismatch")
        meta = json.loads((base / (key + ".json")).read_text())
        if meta["mode"] != mode:
            raise ValueError("Wrong camera format")
        # Only the rear view kept its camera position from the unlabeled generation.
        expected = "trailArm" if mode == "portrait" else "rear"
        if meta.get("station", "rear") != expected:
            raise ValueError("Wrong training camera station")
        burst = frames_from(base / (key + ".jpg"))
        groups = samples(burst, np.array(label["dots"], float), 1375 + i)
        for (x, y), group in zip((dense, detail), groups, strict=True):
            for j, (image, target) in enumerate(group):
                x[i * len(group) + j] = image
                y[i * len(group) + j] = target
    return dense, detail


def update(net, data, device, is_dense):
    import torch

    from vision.trajectory_net import loss

    # Fine-tune with the original detector and refiner objectives.
    net.train()
    images, labels = [torch.from_numpy(z) for z in data]
    opt = torch.optim.AdamW(net.parameters(), lr=0.00018 if is_dense else 0.00012)
    scheduler = torch.optim.lr_scheduler.CosineAnnealingLR(opt, 2, eta_min=0.00003)
    axis = torch.arange(20) * 8 + 0.5
    grid = torch.stack(torch.meshgrid(axis, axis, indexing="xy"), -1).to(device)
    losses = []
    for epoch in range(2):
        total = torch.zeros((), device=device)
        for ids in torch.randperm(len(images)).split(128):
            x, y = images[ids], labels[ids].to(device)
            opt.zero_grad(set_to_none=True)
            if is_dense:
                output = net(x.repeat_interleave(3, dim=-1).to(device))
                cost = loss(output, y, grid)
            else:
                pred, scale = net(x.to(device))
                delta = (pred - y).abs()
                cost = (delta * torch.exp(-scale) + scale + 0.4 * delta).mean()
            cost.backward()
            opt.step()
            total += cost.detach() * len(ids)
        scheduler.step()
        mean = float(total.item() / len(images))
        if not np.isfinite(mean):
            raise ValueError("Non-finite training loss")
        losses.append(mean)
        print(type(net).__name__, epoch + 1, mean, flush=True)
    return losses


def train(pilot, root, mode, weights, count, device):
    from vision.scene_policy import deprecated

    deprecated("dual_ball.train")


def _train_archived(pilot, root, mode, weights, count, device):
    import torch

    if mode not in ("portrait", "horizontal"):
        raise ValueError("Unknown format")
    models = root / mode / "models"
    output = models / "ball"
    if output.exists():
        raise FileExistsError(output)
    schedule_rows = schedule(pilot, count)
    torch.manual_seed(1862)
    reader = BallReader(weights, device)
    dense, detail = training_data(root, mode, schedule_rows)
    print(mode, len(schedule_rows), "windows ready", flush=True)
    report = dict(
        mode=mode,
        device=device,
        events=count,
        windows=len(schedule_rows),
        ordered_ids_sha256=hashlib.sha256(
            json.dumps(schedule_rows).encode()
        ).hexdigest(),
        dense_samples=len(dense[0]),
        precision_samples=len(detail[0]),
        models={},
    )
    models.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(dir=models) as work:
        for name, net, data in (
            ("dense-15.pt", reader.dense, dense),
            ("precision.pt", reader.detail, detail),
        ):
            losses = update(net, data, device, net is reader.dense)
            file = Path(work) / name
            torch.save({k: v.detach().cpu() for k, v in net.state_dict().items()}, file)
            report["models"][name] = dict(
                loss=losses,
                starting_sha256=hashlib.sha256(
                    (weights / name).read_bytes()
                ).hexdigest(),
                sha256=hashlib.sha256(file.read_bytes()).hexdigest(),
            )
        (Path(work) / "training.json").write_text(
            json.dumps(report, indent=2, allow_nan=False) + "\n"
        )
        Path(work).rename(output)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pilot", type=Path)
    parser.add_argument("root", type=Path)
    parser.add_argument("mode", choices=("portrait", "horizontal"))
    parser.add_argument("weights", type=Path)
    parser.add_argument("--count", type=int, default=1200)
    parser.add_argument("--device", choices=("cpu", "mps"), default="cpu")
    args = parser.parse_args()
    train(**vars(args))


if __name__ == "__main__":
    main()
