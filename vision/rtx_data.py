"""Pack independent 27-pose Omniverse camera clips and expose RGB without truth."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import subprocess
from pathlib import Path

import numpy as np

from vision.tee_study import VIEWS
from vision.temporal_real import crop_box
from vision.temporal_stream import checksum, read, write

COUNTS = {"train": 1170, "dev": 156, "test": 234}
PRESETS = Path(__file__).resolve().parents[1] / "examples/dimple-camera"


def sources(root):
    d = read(root / "protocol/sources.json")
    return Path(d["previous"]), Path(d["phone"])


def settings(root, split):
    return read(Path(root) / "settings" / (split + ".json"))


def labels(root, split):
    """Restricted to supervision or post-freeze scoring. Keep angle siblings together."""
    root = Path(root)
    if split not in COUNTS:
        raise ValueError("Invalid partition")
    if split == "test" and not (root / "predictions.json").exists():
        raise ValueError("Seal blind predictions before scoring")
    previous, _ = sources(root)
    folder = root if split == "test" else previous
    stamps = read(root / "protocol/targets.json")
    files = [root / "keys" / (split + s + ".json") for s in ("", "-metrics")]
    if any(checksum(f) != stamps[f.name] for f in files):
        raise ValueError("Changed target file")
    truth, metrics = map(read, files)
    out = {r["id"]: dict(r, event=metrics[r["id"]]) for r in truth}
    for f in sorted((folder / "plans").glob("club??.json")):
        for shot in read(f)["shots"]:
            if shot["id"] in out:
                out[shot["id"]]["shot"] = shot
    if len(out) != COUNTS[split] or any("shot" not in r for r in out.values()):
        raise ValueError("Incomplete supervision")
    return out


def indoor(root, view):
    """One shared native capture. Return estimated resting center and radius in crop coordinates."""
    if view not in VIEWS:
        raise ValueError("Unknown camera")
    _, pilot = sources(Path(root))
    path = pilot / view
    report = read(path / "report.json")
    center = np.asarray(report["setup_native"])
    radius = report["response"]["source"]["radius_px"]
    fp = path / ("frames.gray" if view == "lead" else "recorded.npz")
    if checksum(fp) != next(
        r["asset_sha256"]
        for r in read(Path(root) / "protocol/supplement.json")
        if r["modality"] == "rendered" and r["view"] == view
    ):
        raise ValueError("Changed indoor capture")
    if view == "lead":
        data = np.memmap(fp, dtype="u1", mode="r", shape=(176, 540, 960))
        center = (center - 0.5) / 2
        x, y = np.rint(center).astype(int) - 96
        gray = data[:, y : y + 192, x : x + 192]
        return (
            np.repeat(gray[..., None], 3, axis=-1),
            center - [x, y],
            float(radius / 2),
        )
    x, y, side = crop_box(view, (center - 0.5) / 2)
    xy = (center - [x, y] + 0.5) * 192 / side - 0.5
    if view == "behind":
        xy = np.array([191 - xy[1], xy[0]])
    with np.load(fp, allow_pickle=False) as a:
        pixels = a["pixels"]
    if pixels.shape != (176, 192, 192, 3):
        raise ValueError("Missing incident frames")
    return pixels, xy, float(radius * 192 / side)


def adapt(rgb, view, token):
    """Mild response variation without using simulator pose or strike outcome."""
    import cv2

    seed = int(hashlib.sha256((token + view).encode()).hexdigest()[:15], 16)
    rng = np.random.default_rng(seed)
    target = "behind" if view == "behind" else "trail"
    mode = "steady" if target == "trail" and rng.integers(2) else "varying"
    preset = read(PRESETS / f"{target}-{mode}.json")
    # Approximate working-scale phone observations. Preserve different mat and ball colors.
    sigma = rng.uniform(0.30, 0.85)
    gain = rng.uniform(0.75, 1.08)
    bias = rng.uniform(-6, 6)
    flicker = preset["alternating_luma"]
    levels = np.arange(256)
    tables = [
        np.rint(np.clip(gain * levels + bias + phase * flicker, 0, 255)).astype("u1")
        for phase in (-1, 1)
    ]
    noise = rng.normal(0, preset["noise_sigma"], (2, 192, 192)).astype("f")
    out = np.empty_like(rgb)
    for j, im in enumerate(rgb):
        phase = (j + seed) % 2
        a = cv2.LUT(cv2.GaussianBlur(im, (5, 5), sigma), tables[phase])
        a = cv2.add(a, cv2.merge([noise[phase]] * 3), dtype=cv2.CV_8U)
        if view == "lead":
            a = cv2.cvtColor(cv2.cvtColor(a, cv2.COLOR_RGB2GRAY), cv2.COLOR_GRAY2RGB)
        out[j] = a
    return out


def encode(path, rows):
    """Stream bounded-memory RGB to a single independent H.264 GOP per view of an event."""
    cmd = [
        "ffmpeg",
        "-nostdin",
        "-v",
        "error",
        "-xerror",
        "-n",
        "-f",
        "rawvideo",
        "-s",
        "192x192",
        "-pix_fmt",
        "rgb24",
        "-framerate",
        "240",
        "-i",
        "pipe:0",
        "-an",
        "-vf",
        "format=yuv420p",
        "-filter_threads",
        "1",
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "17",
        "-threads",
        "2",
        "-g",
        "27",
        "-bf",
        "0",
        "-sc_threshold",
        "0",
        "-video_track_timescale",
        "60000",
        str(path),
    ]
    with subprocess.Popen(cmd, stdin=subprocess.PIPE) as p:
        try:
            for row in rows:
                p.stdin.write(row.tobytes())
        finally:
            p.stdin.close()
        if p.wait() != 0:
            raise ValueError("Encoder failed")


def ingest(root, src, number):
    """Verify raw RTX frames. Retired test shots never enter a fit."""
    import cv2

    cv2.setNumThreads(1)
    previous, _ = sources(root)
    name = f"club{number:02d}"
    prior = src.parent.resolve() == (previous / "captures").resolve()
    if (
        prior
        and checksum(src) != read(previous / "receipts" / (name + ".json"))["source"]
    ):
        raise ValueError("Wrong source bytes")
    plan = (previous if prior else root) / "plans" / (name + ".json")
    lookup = {
        (a["event_id"], a["view"]): a for a in read(root / "protocol/inventory.json")
    }
    with np.load(src, allow_pickle=False) as f:
        ids = f["ids"].tolist()
        if ids != [s["id"] for s in read(plan)["shots"]]:
            raise ValueError("Wrong render order")
        rgb = f["pixels"]
    if rgb.shape != (40 if prior else 6, 27, 3, 192, 192, 3) or rgb.dtype != np.uint8:
        raise ValueError("Wrong RGB geometry")
    for split in ("train", "dev") if prior else ("test",):
        folder = root / "video" / split
        folder.mkdir(parents=True, exist_ok=True)
        file = folder / (name + ".mp4")
        entries = []

        def sequence():
            for i, token in enumerate(ids):
                for j, view in enumerate(VIEWS):
                    a = lookup.get((token, view))
                    if a is None or a["split"] != split:
                        continue
                    rgb_one = np.ascontiguousarray(rgb[i, :, j])
                    digest = hashlib.sha256(rgb_one.tobytes()).hexdigest()
                    if prior and a["asset_sha256"] != digest:
                        raise ValueError("RGB hash changed")
                    entries.append([token, view, digest])
                    yield adapt(rgb_one, view, token)

        if file.with_suffix(".json").exists():
            verify(file)
            continue
        encode(file, sequence())
        if len(entries) != COUNTS[split] * 3 // 39:
            raise ValueError("Unbalanced club count")
        write(
            file.with_suffix(".json"),
            dict(source=checksum(src), sha256=checksum(file), entries=entries),
        )


def verify(file):
    info = read(file.with_suffix(".json"))
    if checksum(file) != info["sha256"]:
        raise ValueError("Video changed")
    return info


def decode(file):
    import cv2

    cap = cv2.VideoCapture(str(file), cv2.CAP_FFMPEG, [cv2.CAP_PROP_N_THREADS, 1])
    try:
        if not cap.isOpened() or abs(cap.get(cv2.CAP_PROP_FPS) - 240) > 0.01:
            raise ValueError("Expected 240 Hz video")
        for token, view, _ in verify(file)["entries"]:
            block = np.empty((27, 192, 192, 3), dtype="u1")
            for i in range(len(block)):
                ok, bgr = cap.read()
                if not ok or bgr.shape != (192, 192, 3):
                    raise ValueError("Incomplete exposure")
                block[i] = bgr[:, :, ::-1]
            yield token, view, block
        if cap.read()[0]:
            raise ValueError("Trailing exposure")
    finally:
        cap.release()


def clips(root, split):
    if split not in COUNTS:
        raise ValueError("Unknown split")
    root = Path(root)
    seen = set()
    for i in range(39):
        for token, view, poses in decode(root / "video" / split / f"club{i:02d}.mp4"):
            if (token, view) in seen or view not in VIEWS:
                raise ValueError("Repeated or unknown camera")
            seen.add((token, view))
            yield token, view, poses
    if len(seen) != 3 * COUNTS[split]:
        raise ValueError("Missing clips")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--new", type=Path)
    parser.add_argument("--first", type=int, default=0)
    parser.add_argument("--end", type=int, default=39)
    args = parser.parse_args()
    if args.new:
        ingest(args.root, args.new, int(args.new.stem[-2:]))
    else:
        old, _ = sources(args.root)
        for i in range(args.first, args.end):
            ingest(args.root, old / "captures" / f"club{i:02d}.npz", i)
            print("Packed", i, flush=True)


if __name__ == "__main__":
    main()
