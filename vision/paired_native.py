"""Run the Mac camera executables on development renders, without the answer key."""

import argparse
import json
import math
import os
import struct
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

import cv2
import numpy as np

from vision.engine_video import native_club
from vision.portrait_native.run import FIELDS


def load(folder, view):
    meta = json.loads((folder / f"{view}.json").read_bytes())
    with np.load(folder / f"{view}.npz", allow_pickle=False) as a:
        raw = a["jpeg"]
        ends = a["ends"]
    if len(ends) != meta["stop"] - meta["start"] or ends[-1] != len(raw):
        raise ValueError("Incomplete frame sequence")
    if view == "Trail":
        return meta, raw.tobytes()
    return meta, np.stack(
        [
            cv2.imdecode(frame, cv2.IMREAD_GRAYSCALE)
            for frame in np.split(raw, ends[:-1])
        ]
    )


def reply(proc, data):
    proc.stdin.write(data)
    proc.stdin.flush()
    line = proc.stdout.readline()
    if not line:
        raise RuntimeError(f"Native worker terminated: {proc.args}")
    return json.loads(line)


def portrait(proc, folder):
    m, frames = load(folder, "Behind")
    m["station"] = "trailArm"
    payload = {k: m[k] for k in FIELDS}
    raw = json.dumps(
        dict(payload, id=folder.name, teeMM=round(m["tee"] * 1000)), allow_nan=False
    ).encode()
    if frames.shape != (16, 192, 464):
        raise ValueError("Invalid portrait crop")
    row = reply(proc, struct.pack("<I", len(raw)) + raw + frames.tobytes())
    if row["id"] != folder.name:
        raise ValueError("Mismatched portrait response")
    return row


def lead(binary, folder, pack):
    m, frames = load(folder, "Lead")
    header = struct.pack(
        "<6d",
        len(frames),
        240,
        math.degrees(2 * math.atan(480 / m["focal"])),
        58,
        *m["tap"],
    )
    if frames.shape[1:] != (540, 960):
        raise ValueError("Invalid Lead frame size")
    env = dict(
        PATH=os.environ["PATH"],
        STRIKE_OPTICAL="0",
        STRIKE_EXPOSURE_SECONDS=str(m["exposure"]),
        STRIKE_FIT=str(pack / "StrikeFit.json"),
        STRIKE_NETWORK_DIR=str(pack / "Strike"),
    )
    return json.loads(
        subprocess.check_output(
            [binary], input=header + frames.tobytes(), env=env, cwd=binary.parent
        )
    )


def trail(proc, folder):
    m, frames = load(folder, "Trail")
    c = {
        k: m[k]
        for k in ("up", "focal", "height", "tee", "k1", "readout", "ball", "target")
    }
    with TemporaryDirectory() as tmp:
        root = Path(tmp)
        (root / "setup.json").write_text(
            json.dumps(dict(calibration=c, club=native_club(m["club"])))
        )
        # Match the automatic recorder's 53 frames after departure.
        pad = 53 - m["stop"]
        subprocess.run(
            [
                "ffmpeg",
                "-nostdin",
                "-loglevel",
                "error",
                "-threads",
                "1",
                "-f",
                "mjpeg",
                "-r",
                "240",
                "-i",
                "-",
                "-vf",
                f"tpad=stop={pad}:stop_mode=clone,format=yuv420p",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-threads",
                "2",
                "-crf",
                "18",
                str(root / "swing.mp4"),
            ],
            input=frames,
            check=True,
        )
        return reply(proc, (tmp + "\n").encode())


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for key in ("data", "native", "output"):
        p.add_argument(key, type=Path)
    p.add_argument("--start", default=0, type=int)
    p.add_argument("--stop", default=550, type=int)
    p.add_argument(
        "--views",
        nargs="+",
        choices=["Behind", "Trail", "Lead"],
        default=["Behind", "Trail", "Lead"],
    )
    args = p.parse_args()
    cv2.setNumThreads(1)
    native = args.native.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    workers = {}
    try:
        for view in args.views:
            if view != "Lead":
                binary = native / ("Portrait-run" if view == "Behind" else "Trail-run")
                workers[view] = subprocess.Popen(
                    [binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE
                )
        for i in range(args.start, args.stop):
            folder = args.data / f"{i:03}"
            for view in args.views:
                path = args.output / f"{i:03}-{view}.json"
                if path.exists():
                    raise FileExistsError(path)
                if view == "Lead":
                    row = lead(native / "Lead-run", folder, native / "Experimental")
                elif view == "Behind":
                    row = portrait(workers[view], folder)
                else:
                    row = trail(workers[view], folder)
                path.write_text(json.dumps(row, allow_nan=False))
            print(i, flush=True)
    finally:
        for view, worker in workers.items():
            if view == "Behind" and worker.poll() is None:
                worker.stdin.write(bytes(4))
            worker.stdin.close()
            worker.wait()


if __name__ == "__main__":
    main()
