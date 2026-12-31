"""Learn five visible clubhead centers directly from a pre-contact portrait burst."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
from pathlib import Path

import numpy as np
import torch
from torch import nn

HEIGHT, WIDTH = 176, 320


def patch(images, address):
    """Match the phone's 2x box filter and integer crop. No flight images."""
    if images.shape != (5, 256, 464) or not np.isfinite(address).all():
        raise ValueError("Expected five extended portrait frames")
    x = int(np.clip(np.floor(address[0]) - 176, 0, 464 - WIDTH))
    y = int(np.clip(np.floor(address[1]) - 66, 0, 256 - HEIGHT))
    a = images[:, y : y + HEIGHT, x : x + WIDTH].reshape(
        5, HEIGHT // 2, 2, WIDTH // 2, 2
    )
    return ((a.sum((2, 4), dtype=np.uint16) + 2) // 4).astype(np.uint8), np.array(
        [x, y]
    )


def training_set(folder, seen):
    import cv2

    frames, coords, groups = [], [], set()
    inputs, answers = folder / "inputs", folder / "answers"
    keys = {p.stem for p in answers.glob("*.json")}
    if (
        not keys
        or keys != {p.stem for p in inputs.glob("*.json")}
        or keys != {p.stem for p in inputs.glob("*.jpg")}
    ):
        raise ValueError("Unpaired images and labels")
    for key in sorted(keys):
        answer = json.loads((answers / (key + ".json")).read_text())
        if answer["family"] in seen:
            raise ValueError("Shot family reused across datasets")
        groups.add(answer["family"])
        meta = json.loads((inputs / (key + ".json")).read_text())
        images = cv2.imread(str(inputs / (key + ".jpg")), cv2.IMREAD_GRAYSCALE)
        if images is None or images.shape != (5 * 256, 464):
            raise ValueError("Invalid luma burst")
        crop, origin = patch(images.reshape(5, 256, 464), meta["address"])
        points = np.array(
            [p if p is not None else [-999, -999] for p in answer["centers"]]
        )
        frames.append(crop)
        coords.append(points - origin)
    seen.update(groups)
    return torch.from_numpy(np.stack(frames)), torch.from_numpy(
        np.stack(coords)
    ).float()


class ClubHead(nn.Module):
    """A temporal convolutional detector with one heatmap per observation."""

    def __init__(self):
        super().__init__()
        blocks = []
        previous = 10
        for i, channels in enumerate((24, 32, 40, 48, 48, 32)):
            blocks.extend(
                [
                    nn.Conv2d(
                        previous,
                        channels,
                        5 if not i else 3,
                        2 if not i else 1,
                        2 if not i else 1,
                        bias=False,
                    ),
                    nn.BatchNorm2d(channels),
                    nn.ReLU(),
                ]
            )
            previous = channels
        self.layers = nn.Sequential(*blocks, nn.Conv2d(previous, 5, 1))

    def forward(self, pixels):
        x = (pixels - 110) / 80
        return self.layers(torch.cat([x, (x - x.mean(1, keepdim=True)) * 2], 1))


def train(root, output, device, epochs):
    from vision.scene_policy import deprecated

    deprecated("portrait_club.train")


def _train_archived(root, output, device, epochs):
    import cv2

    cv2.setNumThreads(1)
    torch.manual_seed(2741)
    torch.set_num_threads(3)
    seen = set()
    frames, centers = training_set(root / "train", seen)
    train_families = sorted(seen)
    dev, targets = training_set(root / "dev", seen)
    output.mkdir(parents=True)
    net = ClubHead().to(device)
    yy, xx = torch.meshgrid(
        torch.arange(HEIGHT // 4), torch.arange(WIDTH // 4), indexing="ij"
    )
    grid = (torch.stack((xx, yy), -1).float() * 4 + 0.5).to(device)
    optimizer = torch.optim.AdamW(net.parameters(), lr=0.003)
    schedule = torch.optim.lr_scheduler.CosineAnnealingLR(
        optimizer, epochs, eta_min=0.00012
    )
    best = -1
    for epoch in range(epochs):
        net.train()
        for idx in torch.randperm(len(frames)).split(48):
            data = frames[idx].float().to(device)
            pts = centers[idx].to(device)
            # Same spatial registration for all five observations.
            gain = 0.5 + torch.rand(len(idx), 1, 1, 1, device=device)
            noise = torch.rand(len(idx), 1, 1, 1, device=device) * 4
            data = (data - 110) * gain + 70 + 80 * torch.rand_like(gain)
            # Motionless backgrounds with sensor noise provide no head target.
            static = torch.rand_like(gain) < 0.085
            data = (
                torch.where(static, data[:, :1], data) + torch.randn_like(data) * noise
            )
            visible = (
                (pts >= 3)
                & (pts < torch.tensor([WIDTH - 3, HEIGHT - 3], device=device))
            ).all(-1)
            dist = ((pts[:, :, None, None, :] - grid) ** 2).sum(-1)
            heat = (
                torch.exp(-dist / (2 * 4.5**2)) * visible[:, :, None, None] * (~static)
            )
            pred = net(data.clamp(0, 255))
            # Suppress the vast majority of easy background locations.
            prob = pred.sigmoid()
            loss = (
                ((prob - heat) ** 2) * (heat * 8 + prob.detach() ** 2 + 0.02)
            ).sum() / len(idx)
            optimizer.zero_grad()
            loss.backward()
            optimizer.step()
        schedule.step()
        net.eval()
        with torch.no_grad():
            logits = torch.cat(
                [net(batch.float().to(device)).cpu() for batch in dev.split(64)]
            )
            conf, indices = logits.flatten(2).sigmoid().max(-1)
            predicted = grid.cpu().reshape(-1, 2)[indices]
            error = torch.linalg.vector_norm(predicted - targets, dim=-1)
            hit = ((error < 6) & (conf >= 0.40)).sum().item()
            wrong = ((error >= 6) & (conf >= 0.40)).sum().item()
            score = hit - 2 * wrong
            print(
                epoch + 1, "hits", hit, "wrong", wrong, "of", error.numel(), flush=True
            )
            if score > best:
                best = score
                torch.save(net.state_dict(), output / "head.pt")
                info = dict(
                    epoch=epoch + 1,
                    train=len(frames),
                    dev=len(dev),
                    seed=2741,
                    sha256=hashlib.sha256(
                        (output / "head.pt").read_bytes()
                    ).hexdigest(),
                    trainFamilies=train_families,
                    families=sorted(seen),
                )
                (output / "fit.json").write_text(json.dumps(info))
    if not (output / "head.pt").exists():
        raise RuntimeError("No development candidate qualified")


def export(output):
    import coremltools as ct

    checkpoint = output / "head.pt"
    if (
        hashlib.sha256(checkpoint.read_bytes()).hexdigest()
        != json.loads((output / "fit.json").read_text())["sha256"]
    ):
        raise ValueError("Checkpoint hash mismatch")
    net = ClubHead()
    net.load_state_dict(torch.load(checkpoint, map_location="cpu", weights_only=True))
    net.eval()
    torch.manual_seed(2741)
    pixels = torch.randint(0, 256, (1, 5, HEIGHT // 2, WIDTH // 2)).float()
    model = ct.convert(
        torch.jit.trace(net, pixels),
        inputs=[ct.TensorType(name="pixels", shape=pixels.shape)],
        outputs=[ct.TensorType(name="result")],
        convert_to="neuralnetwork",
        minimum_deployment_target=ct.target.iOS14,
        compute_units=ct.ComputeUnit.CPU_ONLY,
    )
    actual = model.predict({"pixels": pixels.numpy()})["result"]
    np.testing.assert_allclose(actual, net(pixels).detach().numpy(), atol=0.002)
    (output / "PortraitClub.bin").write_bytes(model.get_spec().SerializeToString())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--device", default="cpu")
    parser.add_argument("--epochs", type=int, default=23)
    parser.add_argument("--export-only", action="store_true")
    args = parser.parse_args()
    if args.export_only:
        export(args.output)
    else:
        train(args.root, args.output, args.device, args.epochs)
