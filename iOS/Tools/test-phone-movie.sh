#!/bin/bash
# macOS smoke test. Pass an existing binary to skip compilation.
set -euo pipefail
tools="$(cd "$(dirname "$0")" && pwd)"
work=$(mktemp -d "${TMPDIR:-/tmp}/dimple-movie.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
exe="${1:-$work/PhoneMovie}"
if [[ $# -eq 0 ]]; then xcrun swiftc -O "$tools/PhoneMovie.swift" -o "$exe"; fi
python3 - "$exe" "$work" <<'PY'
import json
import pathlib
import subprocess as sp
import sys

exe, directory = sys.argv[1], pathlib.Path(sys.argv[2])
clock = directory / "clock.json"
# 60 kHz PTS, alternating cadence, plus an intentional missing frame.
ticks = [(i * 501) // 2 + 250 * (i >= 19) for i in range(68)]
clock.write_text(json.dumps(ticks))
red = bytes([255, 0, 0]) * 1920 * 1080
blue = bytes([0, 0, 255]) * 1920 * 1080
for view in ("behind", "trail", "lead"):
    movie = directory / (view + ".mov")
    gray = directory / (view + ".gray")
    cmd = [exe, view, clock, movie] + ([gray] if view == "lead" else [])
    with sp.Popen(cmd, stdin=sp.PIPE) as child:
        for i in range(len(ticks)):
            child.stdin.write(red if i < 35 else blue)
        child.stdin.close()
        assert child.wait(timeout=40) == 0
    meta = json.loads(sp.check_output([
        "ffprobe", "-loglevel", "error", "-show_frames", "-show_streams",
        "-of", "json", movie,
    ]))
    s, = meta["streams"]
    frames = meta["frames"]
    rotation = next((a["rotation"] for a in s.get("side_data_list", []) if "rotation" in a), 0)
    print(view, s["codec_name"], s["profile"], s["level"], s["pix_fmt"], s["time_base"],
          s["has_b_frames"], rotation, len(frames), [i for i,f in enumerate(frames) if f["key_frame"]])
    assert (s["width"], s["height"], s["time_base"]) == (1920, 1080, "1/60000")
    assert s["codec_name"] == "h264" and s["pix_fmt"] == "yuv420p"
    assert s["has_b_frames"] == 0 and all(f["pict_type"] != "B" for f in frames)
    assert rotation == (-90 if view == "behind" else 0)
    assert [f["pts"] for f in frames] == ticks
    assert frames[0]["key_frame"] and any(f["key_frame"] for f in frames[1:61])
    if view == "lead":
        stride = 960 * 540
        assert gray.stat().st_size == stride * len(ticks)
        with gray.open("rb") as f:
            for i in range(len(ticks)):
                frame = f.read(stride)
                expected = 76 if i < 35 else 29
                assert abs(frame[stride//2] - expected) <= 1
    # A failed second invocation must preserve existing output.
    refuse = sp.run(cmd, input=b"", capture_output=True)
    assert refuse.returncode and b"distinct new" in refuse.stderr

for sample, data in [([0,0],b""), ([0,250],red), ([0,250],red + blue + b"!")]:
    clock.write_text(json.dumps(sample))
    movie, gray = directory / "reject.mov", directory / "reject.gray"
    result = sp.run([exe, "lead", clock, movie, gray], input=data, capture_output=True)
    assert result.returncode and not movie.exists() and not gray.exists()
PY
