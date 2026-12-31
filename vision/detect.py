"""Learn objectness, subpixel center offsets and apparent diameter from RGB crops."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
from pathlib import Path

import cv2
import numpy as np
import torch
from torch import nn

from vision.color_candidates import candidates as color_candidates
from vision.curriculum import with_panel
from vision.dataset import read
from vision.models.active.ball import BallNet

SIZE = 32
torch.set_num_threads(4)


def proposals(rgb):
    # Highlight compact bright objects across the full image, without a tee ROI.
    light = cv2.min(cv2.min(rgb[:, :, 0], rgb[:, :, 1]), rgb[:, :, 2])
    contrast = cv2.subtract(light, cv2.blur(light, (29, 29)))
    mask = ((contrast > 32) & (light > 128)) | ((contrast > 16) & (light > 173))
    contours = []
    for m in (mask, light > 158):
        contours.extend(
            cv2.findContours(
                m.astype(np.uint8), cv2.RETR_LIST, cv2.CHAIN_APPROX_SIMPLE
            )[0]
        )
    entries = []
    for contour in contours:
        x, y, w, h = cv2.boundingRect(contour)
        if 3 <= w <= 28 and 3 <= h <= 28 and 0.28 < w / h < 3 and w * h >= 12:
            entries.append((w * h, x + (w - 1) / 2, y + (h - 1) / 2))
    points = []
    for _, x, y in sorted(entries, reverse=True):
        if not any((x - a) ** 2 + (y - b) ** 2 < 9 for a, b in points):
            points.append((x, y))
        if len(points) == 24:
            break
    return points


def patch(rgb, xy):
    return cv2.getRectSubPix(rgb, (SIZE, SIZE), tuple(map(float, xy)))


def prepare(folder, coverage):
    rng = np.random.default_rng(145)
    patches = []
    labels = []
    for path in with_panel(folder, coverage, "train"):
        frames, _, truth, info = read(path)
        # A bright-object proposal can miss an entire colored-ball strike.
        # Supervise one visible position in every mandatory training clip.
        if info.get("curriculum"):
            visible = np.flatnonzero(truth[:, 3] > 0.72)
            if not len(visible):
                raise ValueError(f"No visible training target for {path.name}")
            index = rng.choice(visible)
            x, y, d = truth[index, :3]
            center = np.array([x, y]) + rng.uniform(-2, 2, 2)
            patches.append(patch(frames[index], center))
            labels.append([1, (x - center[0]) / 4, (y - center[1]) / 4, (d - 11) / 6])
        for frame, (x, y, d, visibility, _) in zip(frames, truth):
            points = proposals(frame)
            negatives = 0
            for a, b in points:
                dist = np.hypot(a - x, b - y)
                if dist < 6 and visibility > 0.72:
                    for jitter in [[0, 0], rng.uniform(-2, 2, 2)]:
                        center = np.array([a, b]) + jitter
                        patches.append(patch(frame, center))
                        labels.append(
                            [1, (x - center[0]) / 4, (y - center[1]) / 4, (d - 11) / 6]
                        )
                elif dist > d * 0.5 + 5 and negatives < 3:
                    patches.append(patch(frame, [a, b]))
                    labels.append([0, 0, 0, 0])
                    negatives += 1
    if not labels or len({row[0] for row in labels}) != 2:
        raise ValueError("Need both ball and negative examples")
    return torch.tensor(np.array(patches)), torch.tensor(labels, dtype=torch.float32)


def train(folder, path, epochs=18, device="cpu", *, coverage):
    from vision.scene_policy import deprecated

    deprecated("detect.train")


def _train_archived(folder, path, epochs=18, device="cpu", *, coverage):
    torch.manual_seed(19)
    samples, labels = prepare(folder, coverage)
    net = BallNet()
    optimize(net, samples, labels, epochs, device)
    # Preserve legacy checkpoint format.
    torch.save(net.cpu().state_dict(), path)


def optimize(net, samples, labels, epochs, device, lr=0.002):
    print("Crops", len(samples), "positive", int(labels[:, 0].sum()), flush=True)
    samples, labels = samples.to(device), labels.to(device)
    net = net.to(device)
    opt = torch.optim.AdamW(net.parameters(), lr=lr)
    schedule = torch.optim.lr_scheduler.CosineAnnealingLR(opt, epochs, eta_min=0.00018)
    for epoch in range(epochs):
        for batch in torch.randperm(len(samples), device=device).split(192):
            target = labels[batch]
            pred = net(samples[batch])
            score = nn.functional.binary_cross_entropy_with_logits(
                pred[:, 0], target[:, 0]
            )
            error = nn.functional.smooth_l1_loss(
                pred[:, 1:], target[:, 1:], reduction="none", beta=0.12
            )
            loss = score + 4 * (target[:, 0] * error.mean(dim=1)).mean()
            opt.zero_grad()
            loss.backward()
            opt.step()
        schedule.step()
        print(epoch + 1, round(loss.item(), 4), flush=True)


def load(path):
    net = BallNet()
    data = torch.load(path, weights_only=True, map_location="cpu")
    net.color = data.get("proposals") == "rgb-v1"
    net.load_state_dict(data["weights"] if net.color else data)
    return net.eval()


@torch.inference_mode()
def detect(net, frames, *, propose=None):
    # The only inputs are the learned weights and image bytes.
    if propose is None:
        propose = color_candidates if getattr(net, "color", False) else proposals
    boxes = [propose(rgb) for rgb in frames]
    crops = [patch(frame, xy) for frame, items in zip(frames, boxes) for xy in items]
    if not crops:
        return [[] for _ in frames]
    outputs = net(torch.from_numpy(np.stack(crops)))
    outputs[:, 0] = torch.sigmoid(outputs[:, 0])
    result = []
    for points, chunk in zip(boxes, outputs.split(list(map(len, boxes)))):
        candidates = []
        for (u, v), (p, x, y, d) in zip(points, chunk.tolist()):
            if p >= 0.65 and 3 < 11 + 6 * d < 26:
                candidates.append((u + x * 4, v + y * 4, 11 + 6 * d, p))
        result.append(sorted(candidates, key=lambda row: -row[3]))
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument(
        "--coverage", type=Path, required=True, help="Full-frame field panel root"
    )
    parser.add_argument("weights", type=Path)
    parser.add_argument("--device", default="cpu")
    parser.add_argument("--epochs", type=int, default=18)
    args = parser.parse_args()
    train(args.folder, args.weights, args.epochs, args.device, coverage=args.coverage)
