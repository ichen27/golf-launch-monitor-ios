"""Train a stationary-ball refiner specifically for the trail-arm portrait camera."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
import tempfile
from pathlib import Path

import numpy as np

from vision.dual_ball import frames_from, schedule


def crop(frame, xy):
    """Fixed half-pixel center matches the Swift sampling convention."""
    if frame.shape != (192, 464) or frame.dtype != np.uint8:
        raise ValueError("Expected a 464 by 192 grayscale image")
    if np.shape(xy) != (2,) or not np.isfinite(xy).all():
        raise ValueError("Invalid setup mark")
    x, y = np.floor(xy).astype(int)
    if not (15 <= x <= 447 and 15 <= y <= 175):
        raise ValueError("Setup mark must leave space for a 32-pixel crop")
    return frame[y - 15 : y + 17, x - 15 : x + 17], np.array([x + 0.5, y + 0.5])


def samples(frame, dot, rng):
    """Two jittered marks and two background distractors in each stationary image."""
    import cv2

    center = np.asarray(dot[:2])
    diameter = dot[2]
    if not (np.isfinite(dot).all() and 3 < diameter < 24):
        raise ValueError("Invalid projected setup ball")
    for offset in [np.clip(rng.normal(0, 1, 2), -3, 3), rng.uniform(-6, 6, 2)]:
        image, mark = crop(frame, center + offset)
        yield image, [1, *((center - mark) / 4), (diameter - 11) / 6]

    # Radius excludes the entire disk, including a corner of the patch.
    radius = 25 + diameter / 2
    angle = rng.uniform(np.pi, 2 * np.pi)
    near = center + radius * np.array([np.cos(angle), np.sin(angle)])
    # Mine bright edges on the club, background and other objects.
    contrast = cv2.subtract(cv2.blur(frame, (5, 5)), cv2.blur(frame, (25, 25)))
    y, x = np.ogrid[:192, :464]
    valid = (x >= 15) & (x <= 447) & (y >= 15) & (y <= 175)
    valid &= (x - center[0]) ** 2 + (y - center[1]) ** 2 >= radius**2
    j, i = np.unravel_index(np.where(valid, contrast, -1.0).argmax(), frame.shape)
    for xy in (near, (i, j)):
        image, mark = crop(frame, xy)
        if np.linalg.norm(mark - center) <= 16 * np.sqrt(2) + diameter / 2:
            raise ValueError("Negative crop could contain the setup ball")
        yield image, [0, 0, 0, 0]


def read(root, split, key, family=None, miss=None):
    path = root / "inputs" / split
    meta = json.loads((path / (key + ".json")).read_text())
    if meta.get("mode") != "portrait" or meta.get("station") != "trailArm":
        raise ValueError("Wrong setup station")
    truth = json.loads((root / "answers" / split / (key + ".json")).read_text())
    if family is not None and (truth["family"] != family or truth["miss"] is not miss):
        raise ValueError("Wrong training family or whiff flag")
    return frames_from(path / (key + ".jpg"))[0], meta["address"], truth["dots"][0]


def training_data(root, windows):
    images = np.empty((len(windows) * 4, 32, 32), dtype=np.uint8)
    targets = np.empty((len(windows) * 4, 4), dtype=np.float32)
    rng = np.random.default_rng(8302)
    for i, entry in enumerate(windows):
        frame, _, dot = read(root, "train", *entry)
        for j, (image, label) in enumerate(samples(frame, dot, rng)):
            images[i * 4 + j] = image
            targets[i * 4 + j] = label
    return images, targets


def development(root, net):
    """Evaluate every first-frame mark and an offset background control."""
    import torch

    frames = sorted((root / "inputs" / "dev").glob("*.jpg"))
    if not frames:
        raise ValueError("Missing development windows")
    errors, initial, accepted, controls = [], [], 0, 0
    with torch.inference_mode():
        for path in frames:
            frame, mark, dot = read(root, "dev", path.stem)
            patch, center = crop(frame, mark)
            other, _ = crop(frame, np.array(mark) - [48, 0])
            data = torch.from_numpy(np.stack((patch, other)))
            p, q = net(data[..., None].expand(-1, -1, -1, 3)).numpy()
            controls += int(valid(q))
            if valid(p):
                accepted += 1
                xy = center + p[1:3] * 4
                errors.append(
                    [np.linalg.norm(xy - dot[:2]), abs(11 + p[3] * 6 - dot[2])]
                )
                initial.append(np.linalg.norm(np.array(mark) - dot[:2]))
    if not accepted:
        raise ValueError("No setup detections on development")
    return dict(
        windows=len(frames),
        accepted=accepted,
        false_accepts_at_offset=controls,
        mean_initial_px=float(np.mean(initial)),
        mean_refined_px=float(np.mean(errors, axis=0)[0]),
        p95_refined_px=float(np.percentile(np.array(errors)[:, 0], 95)),
        diameter_mae_px=float(np.mean(errors, axis=0)[1]),
    )


def valid(prediction):
    return (
        np.isfinite(prediction).all()
        and prediction[0] >= np.log(0.65 / 0.35)
        and 3 < 11 + 6 * prediction[3] < 24
        and np.max(np.abs(prediction[1:3])) <= 2
    )


def train(pilot, root, output, count=5000, epochs=10, device="cpu"):
    from vision.scene_policy import deprecated

    deprecated("portrait_detector.train")


def _train_archived(pilot, root, output, count=5000, epochs=10, device="cpu"):
    import cv2
    import torch

    from vision.detect import optimize
    from vision.models.active.ball import BallNet

    cv2.setNumThreads(1)
    torch.set_num_threads(2)
    torch.manual_seed(2657)
    if output.exists() or epochs < 1:
        raise ValueError("Use a new model folder and at least one epoch")
    windows = schedule(pilot, count)
    images, targets = training_data(root, windows)
    net = BallNet()
    optimize(
        net,
        torch.from_numpy(images)[..., None].expand(-1, -1, -1, 3),
        torch.from_numpy(targets),
        epochs,
        device,
    )
    net.cpu().eval()
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as directory:
        temp = Path(directory)
        path = temp / "setup.pt"
        torch.save(net.state_dict(), path)
        report = dict(
            device=device,
            epochs=epochs,
            events=count,
            windows=len(windows),
            samples=len(targets),
            positives=int(targets[:, 0].sum()),
            ordered_ids_sha256=hashlib.sha256(json.dumps(windows).encode()).hexdigest(),
            sha256=hashlib.sha256(path.read_bytes()).hexdigest(),
            development=development(root, net),
        )
        text = json.dumps(report, indent=2, allow_nan=False)
        (temp / "training.json").write_text(text + "\n")
        temp.rename(output)
        print(text)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pilot", type=Path)
    parser.add_argument("root", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--count", type=int, default=5000)
    parser.add_argument("--epochs", type=int, default=10)
    parser.add_argument("--device", choices=("cpu", "mps"), default="cpu")
    train(**vars(parser.parse_args()))
