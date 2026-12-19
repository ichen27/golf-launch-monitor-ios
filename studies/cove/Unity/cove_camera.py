"""Generate a repeatable Cypress Cove camera and ball track in Unity yards."""

import argparse
import json
import math
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from terrain import MODEL, RES, height, smooth  # noqa: E402

YARD = 0.9144
RADIUS = 0.04267 / (2 * YARD)
LAUNCH, CONTACT, REST, COUNT = 36, 180, 240, 264
STILLS = ("tee", "bunker", "green", "water")


def driver():
    """Preserve the sampled launch. Continue on the fairway after first contact."""
    shot = next(
        s for s in MODEL["shots"] if s["club"] == "Driver" and s["power"] == 100
    )
    clubs = json.loads((RES / "Pebble.json").read_text())["clubs"]
    spin = next(c["spin"] for c in clubs if c["name"] == shot["club"])
    time, z, y = np.array([[p["t"], p["z"], p["y"]] for p in shot["points"]]).T
    # SwingScopePlayer inclines the height arc to meet the local landing surface.
    y += height(0, z[-1]) * z / z[-1]
    tick = np.clip((np.arange(COUNT) - LAUNCH) / (CONTACT - LAUNCH), 0, 1)
    forward = np.interp(time[-1] * tick, time, z)
    up = np.maximum(np.interp(time[-1] * tick, time, y), height(0, forward) + RADIUS)

    # The Cove preset ends at carry. Use GolfFlight's fairway restitution,
    # spin retention and rolling friction for a short straight runout. Clock
    # the runout separately for the comparison. This is an illustrative replay.
    dt = 0.02
    dz = (z[-1] - z[-2]) / (time[-1] - time[-2])
    dy = (y[-1] - y[-2]) / (time[-1] - time[-2])
    position = z[-1]
    samples = [(position, up[CONTACT])]
    for _ in range(2):
        dy = max(0, -dy * 0.26)
        dz *= 0.44 * max(0.33, 1 - spin / 15500)
        if dy < 0.65 or len(samples) > 1:
            break
        gap = 0
        while True:
            dy -= 9.81 * dt / YARD
            position += dz * dt
            gap += dy * dt
            samples.append((position, height(0, position) + RADIUS + max(0, gap)))
            if gap <= 0:
                break
    while dz > 0:
        dz = max(0, dz - (1.55 / YARD + 0.025 * YARD * dz**2) * dt)
        position += dz * dt
        samples.append((position, height(0, position) + RADIUS))
    phase = np.linspace(0, len(samples) - 1, REST - CONTACT + 1)
    for target, values in zip((forward, up), np.array(samples).T):
        target[CONTACT : REST + 1] = np.interp(phase, np.arange(len(samples)), values)
        target[REST:] = target[REST]
    up = np.maximum(up, height(0, forward) + RADIUS)
    return np.column_stack((np.zeros(COUNT), up, forward))


def frame(eye, aim, ball, fov):
    return dict(eye=list(eye), aim=list(aim), ball=list(ball), fov=float(fov))


def timeline():
    # Hold the address pose, move off the centreline during flight, lag through
    # impact and settle behind the stopped ball. Smooth only the camera motion.
    balls = driver()
    index = np.arange(COUNT)
    air = np.clip((index - LAUNCH) / (CONTACT - LAUNCH), 0, 1)
    follow = smooth(0, 0.3, air)
    close = smooth(0.65, 1, air)
    roll = smooth(CONTACT, REST, index)
    eye = np.column_stack(
        (
            -8.5 * follow + 4.25 * close + 2.5 * roll,
            2.68
            + 0.86 * (balls[:, 1] - RADIUS) * (1 - np.exp(-balls[:, 2] / 24))
            + 9 * follow
            - 3 * close
            - 5.5 * roll,
            balls[:, 2]
            - 7.15
            - 19 * (1 - np.exp(-balls[:, 2] / 19))
            + 10 * close
            + 10 * roll,
        )
    )
    target = balls.copy()
    target[:, 2] += 3.25 + 2 * follow - 2 * close - 2 * roll
    target[:, 1] += (2.68 - RADIUS - 10.4 * math.tan(math.radians(9.7))) * (1 - follow)
    target[:, 1] += 1.1 * follow - 0.85 * roll
    for track in (eye, target):
        for axis in range(3):
            track[:, axis] = np.convolve(
                np.pad(track[:, axis], (6, 6), mode="edge"),
                np.hanning(13) / 6,
                mode="valid",
            )
        track[:] = (
            track[0] + (track - track[0]) * smooth(LAUNCH, LAUNCH + 9, index)[:, None]
        )
    # Keep the coast in view as the ball drops. Ease the lens lower and
    # farther back, then let the ball bounce independently of the pitch.
    descent = smooth(120, CONTACT, index)
    eye[:, 0] -= 1.6 * descent
    eye[:, 1] -= (3.0 - 2.1 * roll) * descent
    eye[:, 2] -= (3.85 - 0.70 * roll) * descent
    distance = np.hypot(target[:, 0] - eye[:, 0], target[:, 2] - eye[:, 2])
    sightline = eye[:, 1] - distance * np.tan(np.radians(9 - 2 * roll))
    target[:, 1] += (sightline - target[:, 1]) * descent
    fov = 40 + 6 * follow - 3 * close - 3 * roll
    return [frame(*args) for args in zip(eye, target, balls, fov)]


def stills():
    def at(x, z, lift):
        return [x, max(height(x, z), -9) + lift, z]

    ball = [0, RADIUS, 0]
    return [
        # ShowCourse requires a camera height of at least 1.7 metres.
        frame([0.58, 1.88, -4.2], [0, 0.10, 5.10], ball, 47),
        frame(at(13, 83, 4.2), at(23, 93, 0.4), ball, 40),
        frame(at(-12, 44, 1.95), at(-20, 48, 1.0), ball, 40),
        frame(at(17, 41, 4.0), at(36, 61, 1.8), ball, 41),
    ]


def write_tracks(out):
    frames, views = timeline(), stills()
    for pose in frames + views:
        x, y, z = pose["eye"]
        if y < max(height(x, z), -9) + 0.6:
            raise ValueError(f"Camera too close to surface at {pose}")
    out.mkdir(parents=True, exist_ok=True)
    for name, data in (("frames", frames), ("stills", views)):
        (out / (name + ".json")).write_text(json.dumps(data, allow_nan=False) + "\n")
    return frames, views


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    write_tracks(parser.parse_args().out)
