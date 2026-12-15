"""Replay a high-speed regulation shot from a local recording and calibration."""

import argparse
import json
from pathlib import Path

import numpy as np

from vision.burst_calibration import align_screen, ball_height
from vision.contrast import BurstCamera, candidates, estimate, link


def observe(path, timestamps, center, start, *, crop=None):
    """Extract the setup frame, resting frames, track and times.

    Center uses 960 × 540 analysis coordinates. Start is a frame index
    near impact. The optional crop is a rectangle in whole
    analysis pixels, in left, top, right, bottom order. An absent track is
    a no-read. A calibration failure raises ValueError.
    """
    import cv2

    t = np.asarray(timestamps)
    if (
        t.ndim != 1
        or start < 90
        or start + 18 > len(t)
        or not np.isfinite(t).all()
        or np.any(np.diff(t) <= 0)
    ):
        raise ValueError("Need monotonic frame times and a full impact window")
    if not 230 <= 1 / np.median(np.diff(t)) <= 250:
        raise ValueError("Expected a 240 fps burst")
    x, y, x1, y1 = (0, 0, 960, 540) if crop is None else crop
    if not (0 <= x < x1 <= 960 and 0 <= y < y1 <= 540):
        raise ValueError("Invalid crop")
    roi = np.s_[2 * y : 2 * y1, 2 * x : 2 * x1]
    cap = cv2.VideoCapture(str(path))
    try:
        if not cap.isOpened() or (cap.get(3), cap.get(4), cap.get(7)) != (
            1920,
            1080,
            len(t),
        ):
            raise ValueError("Expected one timestamp per 1920 by 1080 frame")
        rest = []
        background = []
        motion = []
        # Seeking by nominal frame number can skip images across missing
        # exposures. Decode in order and use the original sample timestamps.
        for j in range(start + 18):
            if not cap.grab():
                raise ValueError("Incomplete recording")
            offset = j - start
            if j != 0 and offset not in (-90, -60, -30, -9, -8, -7) and offset < 0:
                continue
            ok, frame = cap.retrieve()
            if not ok:
                raise ValueError("Unreadable video frame")
            if j == 0:
                first = frame
            if offset in (-90, -60, -30):
                rest.append(frame)
            if offset in (-9, -8, -7):
                background.append(frame[roi].copy())
                if offset == -7:
                    reference = np.median(np.stack(background), axis=0).astype(np.uint8)
            if offset >= 0:
                motion.append(candidates(frame[roi], reference, offset=(x, y)))
    finally:
        cap.release()
    times = t[start : start + 18]
    track = link(motion, times, center)
    return first, rest, track, times


def replay(
    path, timestamps, camera, center, edge, start, *, crop=None, profile_readout=False
):
    """Return mph, elevation, direction, impact time and median pixel error.

    Supply two approximate screen endpoints, or None for automatic proposals
    in a confirmed simulator scene. Weak or ambiguous setup raises ValueError.
    """
    first, rest, track, times = observe(path, timestamps, center, start, crop=crop)
    if len(track) < 5:
        return None
    if edge is None:
        from vision.screen_edge import propose_screen

        edge = propose_screen(first, center)
    camera = align_screen(camera, first, *edge)
    camera, origin = ball_height(camera, rest, center)
    if profile_readout:
        from vision.readout_profile import profile

        return profile(camera, origin, track, times)
    return estimate(camera, origin, track, times)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("movie", type=Path)
    parser.add_argument("config", type=Path)
    parser.add_argument(
        "--auto-screen",
        action="store_true",
        help="Propose the lower hem of a confirmed level simulator screen from frame zero",
    )
    parser.add_argument(
        "--profile-readout",
        action="store_true",
        help="Compare signed scan assumptions on the same track without selecting one",
    )
    args = parser.parse_args()
    cfg = json.loads(args.config.read_text())
    camera = BurstCamera(
        cfg["focal"],
        np.asarray(cfg["rotation"]),
        cfg["height_above_tee"],
        cfg["readout"],
        cfg.get("k1", 0.0),
    )
    reading = replay(
        args.movie,
        cfg["times"],
        camera,
        cfg["ball"],
        None if args.auto_screen else cfg["screen"],
        cfg["start"],
        crop=cfg.get("crop"),
        profile_readout=args.profile_readout,
    )
    print(json.dumps(reading, allow_nan=False))


if __name__ == "__main__":
    main()
