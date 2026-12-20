"""Measure grass transitions in registered 1920x1080 Unity captures.

Run python profile_grass.py before after control --check
Use a matching no-close-grass control for each material, camera and light.
The upper half excludes the ball. Rows count downward from zero.
"""

import argparse
from pathlib import Path

import numpy as np
from PIL import Image

KEYS = ("0404", "0413", "0414", "0406", "0420")
WIDTH, HEIGHT = 1920, 1080
BAND, STEP = 54, 27


def read(folder, key):
    path = folder / f"{key}.png"
    with Image.open(path) as image:
        if image.size != (WIDTH, HEIGHT):
            raise ValueError(f"{path} has size {image.size}, expected 1920x1080")
        return np.asarray(
            image.crop((384, 0, 1536, 540)).convert("RGB"), dtype=np.int16
        )


def contrast(frame):
    # Horizontal luma differences respond to thin blades seen against the turf.
    luma = frame @ np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)
    return np.abs(np.diff(luma, axis=1)).mean(axis=1)


def profiles(frame, control, tol):
    changed = np.abs(frame - control).max(axis=2) > tol
    return 100 * changed.mean(axis=1), contrast(frame) - contrast(control)


def jumps(profile):
    # Compare equal bands on either side of each candidate horizontal edge.
    s = np.r_[0.0, profile.astype(float).cumsum()]
    return (s[2 * STEP :] - 2 * s[STEP:-STEP] + s[: -2 * STEP]) / STEP


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("previous", "revised", "control"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--new-control", type=Path)
    parser.add_argument("--keys", nargs="+", default=KEYS, help="PNG stems to compare")
    parser.add_argument("--tol", type=int, default=3)
    parser.add_argument(
        "--check",
        action="store_true",
        help="Verify the five default poses against their previous transitions.",
    )
    args = parser.parse_args()
    if args.check and (tuple(args.keys) != KEYS or args.tol != 3):
        parser.error("--check requires the default poses and tolerance")
    failures = []
    peaks = []
    if not 0 <= args.tol < 255:
        parser.error("--tol must be in 0..254")
    print(
        f"cover = % of pixels differing by >{args.tol}/255 in any RGB channel vs control"
    )
    print("detail = mean horizontal luma contrast above control (8-bit units)")
    print("x=384..1535, y=0..539. Each column ends at given % of screen height.")
    print(
        f"Peak = largest absolute change from {STEP}px above to {STEP}px below row y."
    )
    print("Old y = change at previous peak. Positive values rise toward foreground.")
    print(
        "view metric version "
        + "".join(f"{x:5}%" for x in range(5, 51, 5))
        + "     peak @ y   old y"
    )
    for key in args.keys:
        control = read(args.control, key)
        before = profiles(read(args.previous, key), control, args.tol)
        if args.new_control:
            control = read(args.new_control, key)
        after = profiles(read(args.revised, key), control, args.tol)
        if args.check:
            # Check against a registered control so a mere color or lighting
            # change cannot make it appear that the empty area is filled.
            if args.new_control and not np.array_equal(
                read(args.control, key), control
            ):
                failures.append(f"{key} control mismatch")
            old_cover, old_detail = before
            new_cover, new_detail = after
            peaks.append(
                (np.max(np.abs(jumps(old_cover))), np.max(np.abs(jumps(new_cover))))
            )
            if new_cover[:270].mean() < old_cover[:270].mean() + 5:
                failures.append(f"{key} no increase in background coverage")
            if new_detail[-BAND:].mean() < 0.90 * old_detail[-BAND:].mean():
                failures.append(f"{key} lost foreground detail")
        for metric, old, new in zip(("cover", "detail"), before, after):
            for version, profile in (("old", old), ("new", new)):
                changes = jumps(profile)
                peak = np.abs(changes).argmax()
                if version == "old":
                    previous_peak = peak
                values = "".join(
                    f"{x:6.1f}" for x in profile.reshape(-1, BAND).mean(axis=1)
                )
                print(
                    f"{key} {metric:6} {version:7} {values} {changes[peak]:+7.2f} "
                    f"@{peak + STEP:3d} {changes[previous_peak]:+7.2f}"
                )
    if args.check:
        previous, revised = np.median(peaks, axis=0)
        print(
            f"Median peak change in coverage, {previous:.1f} to {revised:.1f} percentage points"
        )
        if revised > 0.65 * previous:
            failures.append("median background transition is still too abrupt")
        if failures:
            raise SystemExit(", ".join(failures))
        print("Matched grass transition checks passed")
    print("Curved edges are averaged. These measures do not test motion or frame time.")


if __name__ == "__main__":
    main()
