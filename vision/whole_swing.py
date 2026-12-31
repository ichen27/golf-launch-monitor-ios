"""Render paired 4 s full-body videos with identical camera centers and clocks."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
import subprocess
from pathlib import Path

import numpy as np

from vision.engine_video import CLOCK, read_events, verify, visible_fraction
from vision.whole_motion import FPS, IMPACT, WholeSwing, camera, clip_xy
from vision.whole_render import WholeRenderer

VIEWS = ("side", "control", "hands", "rear", "offset", "ball")
COLORS = ((0.14, 0.49, 0.62), (0.81, 0.32, 0.22), (0.27, 0.35, 0.57))


def placement(
    view, portrait, distance=2.5, height=0.9, tilt=-3.0, readout=0.0, focal=1354.5454
):
    """The hands and rear stations are equidistant from the same ground mark."""
    if view not in VIEWS:
        raise ValueError("Unknown camera station")
    cam = camera(
        portrait,
        distance,
        {"side": 90, "control": 18, "offset": 15}.get(view, 0),
        height,
        tilt,
        focal,
        readout,
        aim_y=0 if view in ("side", "ball", "control") else -0.48,
    )
    if view == "hands":
        cam.eye[:] = [-distance, -0.48, height]
    elif view == "rear":
        cam.eye[:] = [0.0, -distance - 0.48, height]
    if view in ("hands", "rear"):
        cam.aim = cam.eye + np.array(
            [view == "hands", view == "rear", np.tan(np.radians(tilt))]
        )
    return cam


def projected_ball(cam, swing, t):
    """Project the center at the midpoint of the exposure at its scan row."""
    p = cam.project(swing.pose(t)[0])
    if cam.readout:
        for _ in range(5):
            dt = (
                0.5 - (p[0] + 0.5) / cam.width
                if cam.height > cam.width
                else (p[1] + 0.5) / cam.height - 0.5
            )
            p = cam.project(swing.pose(t + cam.readout * np.clip(dt, -0.5, 0.5))[0])
    return p


def write_video(path, cam, frames):
    cmd = [
        "ffmpeg",
        "-nostdin",
        "-loglevel",
        "error",
        "-n",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-s",
        f"{cam.width}x{cam.height}",
        "-r",
        str(FPS),
        "-i",
        "-",
        "-an",
        "-pix_fmt",
        "yuv420p",
        "-c:v",
        "libx264",
        "-threads",
        "4",
        "-preset",
        "veryfast",
        "-crf",
        "19",
        "-bf",
        "0",
        "-profile:v",
        "high",
        "-level:v",
        "5.2",
        "-video_track_timescale",
        str(CLOCK),
        "-movflags",
        "+faststart",
        path,
    ]
    with subprocess.Popen(cmd, stdin=subprocess.PIPE) as proc:
        for rgb in frames:
            proc.stdin.write(memoryview(rgb).cast("B"))
        proc.stdin.close()
        if proc.wait():
            raise RuntimeError("Cannot encode full swing")
    verify(
        path,
        [i * (CLOCK // FPS) for i in range(FPS * 4)],
        width=cam.width,
        height=cam.height,
    )


def projected_rig(cam, joints):
    names = list(joints)
    xyz = np.array(list(joints.values()))
    uv = cam.project(xyz)[:, :2]
    inside = dict(zip(names, clip_xy(cam, xyz).tolist(), strict=True))
    return dict(
        joints=dict(zip(names, uv.round(4).tolist(), strict=True)),
        bodyInFrame=all(v for k, v in inside.items() if k != "club"),
        clubInFrame=inside["club"],
    )


def render(path, cam, swing, body, style, indoor, seed, marking, exposure):
    renderer = WholeRenderer(cam)
    shader = renderer.program
    shader["shaftLength"].value = swing.grip_length
    shader["clutterMode"].value = 1
    shader["venue"].value = 2 if indoor else 0
    shader["markerCount"].value = 0
    frames = []

    def images():
        cache = None
        for i, (j, axes) in enumerate(body):
            t = i / FPS - IMPACT
            # Reuse only the stationary address frames before takeaway.
            label = projected_rig(cam, j)
            ball = projected_ball(cam, swing, t)
            key = "address" if t < (-1.405 / swing.tempo) else None
            if cache is None or not key:
                renderer.draw(j, axes, swing.scale, np.asarray(COLORS[style]))
                rgb, mask = renderer.frame(
                    cam,
                    swing,
                    t,
                    indoor,
                    seed,
                    exposure,
                    5 if abs(t) < 0.05 else 3 if abs(t) < 0.23 else 1,
                    marking=marking,
                )
                visible = visible_fraction(mask, ball[2])
                if key:
                    cache = (rgb, visible)
            else:
                rgb, visible = cache
            label.update(ball=ball.round(5).tolist(), visible=round(visible, 6))
            frames.append(label)
            yield rgb

    try:
        write_video(path, cam, images())
    finally:
        renderer.ctx.release()
    return frames


def kinematics(samples, swing):
    """Ground truth at frame centers. Axis rows are unit vectors in world space."""
    names = list(samples[0][0])
    pos = np.array([[row[k] for k in names] for row, _ in samples])
    angles = {}
    for side in ("left", "right"):
        for start, middle, end in (
            ("Shoulder", "Elbow", "Wrist"),
            ("Hip", "Knee", "Ankle"),
        ):
            a, b, c = (
                pos[:, names.index(side + part)] for part in (start, middle, end)
            )
            u, v = b - a, c - b
            angles[side + middle] = np.arctan2(
                np.linalg.norm(np.cross(u, v), axis=1), np.sum(u * v, axis=1)
            )
    flex = np.column_stack(list(angles.values()))
    times = np.arange(len(samples)) / FPS - IMPACT
    club = np.array([swing.motion(t)[9:18] for t in times])
    return dict(
        names=names,
        positions=pos,
        velocities=np.gradient(pos, 1 / FPS, axis=0),
        orientations=np.array([axes for _, axes in samples]),
        segments=["waist", "chest", "head", "leftFoot", "rightFoot"],
        flexionNames=list(angles),
        flexion=flex,
        flexionRate=np.gradient(flex, 1 / FPS, axis=0),
        shaft=club[:, :3],
        faceNormal=club[:, 3:6],
        faceUp=club[:, 6:9],
        times=times,
    )


def trial(
    root,
    event,
    arc,
    views,
    distance,
    height,
    tilt,
    focal,
    readout,
    stature,
    tempo,
    style,
    indoor,
    marked,
    exposure,
):
    seed = int.from_bytes(hashlib.sha256(event["id"].encode()).digest()[:3], "little")
    swing = WholeSwing(event, arc, seed, stature, tempo)
    samples = [swing.body(i / FPS - IMPACT) for i in range(FPS * 4)]
    key = hashlib.sha256(("whole-v1/" + event["id"]).encode()).hexdigest()[:16]
    lab = root / "answers" / event["split"] / key
    lab.mkdir(parents=True)
    np.savez_compressed(lab / "motion.npz", **kinematics(samples, swing))
    (lab / "event.json").write_text(
        json.dumps(
            dict(
                event=event["id"],
                family=event.get("family", event["id"]),
                delivery=event["delivery"],
                launch=event["launch"],
                shape=event.get("shape"),
                events=swing.events,
                stature=stature,
                tempo=tempo,
                style=style,
                indoor=indoor,
                marked=marked,
                exposure=exposure,
                seed=seed,
            ),
            allow_nan=False,
        )
    )
    for name in views:
        for portrait in (True, False):
            cam = placement(name, portrait, distance, height, tilt, readout, focal)
            label = name + ("-portrait" if portrait else "-landscape")
            leaf = root / "inputs" / event["split"] / key / label
            leaf.mkdir(parents=True)
            print(key, event["club"], label, flush=True)
            frames = render(
                leaf / "swing.mp4",
                cam,
                swing,
                samples,
                style,
                indoor,
                seed,
                3 if marked else 4,
                exposure,
            )
            cfg = dict(
                width=cam.width,
                height=cam.height,
                fps=FPS,
                focal=focal,
                eye=cam.eye.tolist(),
                aim=cam.aim.tolist(),
                scanSeconds=readout,
                scanAxis="-x" if portrait else "+y",
            )
            (leaf / "camera.json").write_text(json.dumps(cfg, allow_nan=False))
            truth = dict(
                **cfg, frames=frames, event=event["id"], view=label, impact=IMPACT
            )
            (lab / (label + ".json")).write_text(json.dumps(truth, allow_nan=False))
            print(
                "done",
                sum(r["bodyInFrame"] for r in frames),
                sum(r["clubInFrame"] for r in frames),
                flush=True,
            )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("events", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--arc", type=Path, required=True)
    parser.add_argument("--views", choices=VIEWS, nargs="+", default=["hands"])
    for field, default in dict(
        distance=2.5,
        height=0.9,
        tilt=-3.0,
        focal=1354.5454,
        scan_ms=0.0,
        exposure_ms=1.0,
        stature=1.78,
        tempo=1.0,
    ).items():
        parser.add_argument("--" + field.replace("_", "-"), type=float, default=default)
    parser.add_argument("--style", type=int, choices=range(len(COLORS)), default=0)
    parser.add_argument("--indoor", action="store_true")
    parser.add_argument("--marked", action="store_true")
    args = parser.parse_args()
    events = read_events(args.events)
    if len(set(args.views)) != len(args.views) or not 0 < args.exposure_ms <= 4.17:
        parser.error("Use unique stations and a positive exposure up to 4.17 ms")
    args.output.mkdir(mode=0o700)
    for event in events:
        trial(
            args.output,
            event,
            args.arc,
            args.views,
            args.distance,
            args.height,
            args.tilt,
            args.focal,
            args.scan_ms / 1000,
            args.stature,
            args.tempo,
            args.style,
            args.indoor,
            args.marked,
            args.exposure_ms / 1000,
        )


if __name__ == "__main__":
    main()
