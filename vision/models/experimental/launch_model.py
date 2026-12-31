"""Bounded correction for a calibrated, already measured flight."""

import numpy as np

from vision.scene import FPS

# Maximum absolute change in mph, elevation degrees and direction degrees.
CAP = np.array([6.0, 1.0, 1.0])


def features(cam, track, estimate):
    """Use only camera calibration, detected flight points and the fitted launch."""
    speed, elevation, heading, impact = estimate
    i, x, y, d = np.asarray(track, dtype=float).T
    if len(i) < 5 or np.any(np.diff(i) <= 0) or np.any(d <= 0):
        raise ValueError("Need five ordered detections with positive diameter")
    t = (i - impact) / FPS + cam.readout * ((y + 0.5) / cam.height - 0.5)
    a, b = np.deg2rad([elevation, heading])
    direction = np.array([np.cos(a) * np.cos(b), np.cos(a) * np.sin(b), np.sin(a)])
    distance = np.linalg.norm(cam.eye)
    view = -cam.eye / distance
    transverse = np.linalg.norm(np.cross(view, direction))
    duration = t[-1] - t[0]
    span = np.hypot(x[-1] - x[0], y[-1] - y[0])
    data = np.array(
        [
            speed,
            elevation,
            heading,
            *view,
            distance,
            cam.focal,
            cam.readout,
            len(i),
            duration,
            span,
            d.mean(),
            d[0] - d[-1],
            transverse,
            1 / max(0.12, transverse),
            speed / max(0.12, transverse),
        ]
    )
    if not np.isfinite(data).all():
        raise ValueError("Invalid camera or track")
    return data


def adjust(model, inputs, estimate):
    if estimate is None:
        return None
    z = (np.asarray(inputs) - model["center"]) / model["scale"]
    hidden = np.tanh(z @ model["w1"] + model["b1"])
    delta = CAP * np.tanh(hidden @ model["w2"] + model["b2"])
    launch = np.asarray(estimate[:3]) + delta
    if not np.isfinite(launch).all():
        raise ValueError("Non-finite launch correction")
    if launch[0] <= 0 or not 0 < launch[1] < 90 or abs(launch[2]) >= 90:
        return list(estimate)
    return [*launch.tolist(), estimate[3]]


def fit(samples, targets):
    from vision.scene_policy import deprecated

    deprecated("launch_model.fit")


def _fit_archived(samples, targets):
    """Fit on all measured training strikes, with no access to test clips."""
    import torch
    from torch import nn

    x = np.asarray(samples, float)
    y = np.asarray(targets, float)
    if x.ndim != 2 or len(x) < 50 or y.shape != (len(x), 3):
        raise ValueError("Need at least 50 paired tracks and three residuals per shot")
    if not np.isfinite(x).all() or not np.isfinite(y).all():
        raise ValueError("Non-finite sample")
    torch.manual_seed(312)
    center = x.mean(axis=0)
    scale = x.std(axis=0).clip(min=1e-6)
    inputs = torch.tensor((x - center) / scale, dtype=torch.float32)
    target = torch.tensor(y / CAP, dtype=torch.float32)
    net = nn.Sequential(
        nn.Linear(x.shape[1], 16), nn.Tanh(), nn.Linear(16, 3), nn.Tanh()
    )
    opt = torch.optim.AdamW(net.parameters(), lr=0.004, weight_decay=0.02)
    for _ in range(80):
        for idx in torch.randperm(len(x)).split(64):
            loss = nn.functional.smooth_l1_loss(
                net(inputs[idx]), target[idx], beta=0.10
            )
            opt.zero_grad()
            loss.backward()
            opt.step()
    return dict(
        center=center,
        scale=scale,
        w1=net[0].weight.detach().numpy().T,
        b1=net[0].bias.detach().numpy(),
        w2=net[2].weight.detach().numpy().T,
        b2=net[2].bias.detach().numpy(),
    )
