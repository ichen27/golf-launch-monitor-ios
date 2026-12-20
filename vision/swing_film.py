"""Encode the frame sequence exported by swing_film.cjs and split it into loops."""

import argparse
import json
import re
import subprocess as sp
from pathlib import Path


def encode(movie, root):
    timeline = json.loads((root / "timeline.json").read_text())
    for item in timeline:
        if (
            not re.fullmatch(r"(?:grip|swing)-[0-9]{4}\.jpg", item["name"])
            or type(item["repeat"]) is not int
            or not 1 <= item["repeat"] <= 120
        ):
            raise ValueError("Invalid frame name or duration")
    if movie.suffix.lower() != ".mp4" or any(
        q.exists()
        for q in (movie, movie.with_name("Grip.gif"), movie.with_name("Swing.gif"))
    ):
        raise ValueError("Supply fresh MP4 and GIF outputs")
    grip = sum(item["repeat"] for item in timeline if item["name"].startswith("grip-"))
    count = sum(item["repeat"] for item in timeline)
    with sp.Popen(
        [
            "ffmpeg",
            "-v",
            "error",
            "-threads",
            "2",
            "-f",
            "image2pipe",
            "-framerate",
            "30",
            "-vcodec",
            "mjpeg",
            "-i",
            "pipe:0",
            "-an",
            "-pix_fmt",
            "yuv420p",
            "-vcodec",
            "libx264",
            "-preset",
            "fast",
            "-threads",
            "2",
            "-crf",
            "15",
            "-movflags",
            "+faststart",
            str(movie),
        ],
        stdin=sp.PIPE,
    ) as pipe:
        for item in timeline:
            pic = (root / item["name"]).read_bytes()
            for k in range(item["repeat"]):
                pipe.stdin.write(pic)
        pipe.stdin.close()
        if pipe.wait():
            raise SystemExit("encoding failed")
    for name, start, end in [("Grip", 0, grip), ("Swing", grip, count)]:
        filt = f"trim=start_frame={start}:end_frame={end},setpts=PTS-STARTPTS,fps=15,scale=760:-1:flags=lanczos,split[s][p];[p]palettegen=max_colors=172:stats_mode=full[pal];[s][pal]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle"
        sp.run(
            [
                "ffmpeg",
                "-v",
                "error",
                "-threads",
                "2",
                "-filter_complex_threads",
                "2",
                "-i",
                str(movie),
                "-filter_complex",
                filt,
                "-loop",
                "0",
                str(movie.with_name(name + ".gif")),
            ],
            check=True,
        )
        print(name, end - start)
    print("Video", count)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("frames", type=Path)
    args = parser.parse_args()
    encode(args.output, args.frames)
