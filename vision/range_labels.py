"""Export one synthetic impact's reference coordinates separately from camera RGB.

python -m vision.range_labels Study plan.json answers [--clip baseline/clip.mp4]
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import csv
import json
import subprocess
from pathlib import Path

import numpy as np

from .swing_stage import BALL_RADIUS, ball_position

FPS = 240
MID = 12
SIZE = (960, 540)


def clock(offsets):
    """Index the central poses and all sharp subframes from the same shot."""
    offsets = np.asarray(offsets, float)
    if (
        offsets.shape != (8,)
        or not np.all(np.isfinite(offsets))
        or np.any(np.diff(offsets) <= 0)
        or np.max(abs(offsets)) >= 0.5 / FPS
    ):
        raise ValueError("Expected ordered offsets inside one video period")
    frames = np.arange(-MID, MID + 1) / FPS
    return frames, frames[:, None] + offsets


def project(camera, points):
    """Dimple world in metres to pixel centres. Preserve off-screen coordinates."""
    eye, axes = (np.asarray(camera[k], float) for k in ("eye", "matrix"))
    focal = camera["focal"]
    size = camera["width"], camera["height"]
    if (
        size not in (SIZE, (540, 960), (720, 960))
        or axes.shape != (3, 3)
        or eye.shape != (3,)
        or not np.allclose(axes @ axes.T, np.eye(3), atol=1e-6)
        or np.linalg.det(axes) < 0
        or not np.isfinite(focal)
        or focal <= 0
    ):
        raise ValueError("Expected the recorded analysis camera")
    xyz = (np.asarray(points) - eye) @ axes.T
    if not np.isfinite(xyz).all() or np.any(xyz[..., 2] <= 0):
        raise ValueError("Expected finite landmarks in front of camera")
    px = (np.array(size) - 1) / 2 + focal * xyz[..., :2] * [1, -1] / xyz[..., 2:]
    return px, xyz[..., 2]


def angles(v):
    """Azimuth positive right and elevation positive up, both in degrees."""
    x, y, z = v
    return np.degrees([np.arctan2(y, x), np.arctan2(z, np.hypot(x, y))])


def scene(study):
    """Use the identical fractional USD transform and face datum as the viewer."""
    from pxr import Usd, UsdGeom

    stage = Usd.Stage.Open(str(study / "animated/Iron.usdc"))
    gear = UsdGeom.Xformable(stage.GetPrimAtPath("/Equipment"))
    shot = json.loads((study / "shot.json").read_text())
    if (
        stage.GetTimeCodesPerSecond() != FPS
        or shot["fps"] != FPS
        or UsdGeom.GetStageUpAxis(stage) != "Y"
        or UsdGeom.GetStageMetersPerUnit(stage) != 1
        or shot["impact"] - MID - 2 < stage.GetStartTimeCode()
        or shot["impact"] + MID + 2 > stage.GetEndTimeCode()
    ):
        raise ValueError("Expected a Y-up, metre, 240 Hz impact study")

    def mesh(name):
        points = UsdGeom.Mesh.Get(stage, "/Equipment/" + name).GetPointsAttr().Get()
        return np.array(points, float)

    grooves = mesh("Head/Grooves")
    face = grooves.mean(0)
    # The iron's scoring lines are coplanar. Local +X points out of the blade.
    normal = np.linalg.svd(grooves - face, full_matrices=False)[2][-1]
    if normal[0] < 0:
        normal *= -1
    local = {
        "clubhead": face,
        "grip": np.zeros(3),
        "butt": [0, 0, mesh("Shaft/Butt")[:, 2].max()],
        "grip_end": [0, 0, mesh("Shaft/Grip")[:, 2].min()],
        "hosel": [0, 0, mesh("Shaft/Hosel")[:, 2].min()],
    }
    offsets = np.asarray(list(local.values()))
    origin = np.array(shot["ball_m"], float)
    origin[1] = 0

    def pose(t, _keep=stage):
        key = shot["impact"] + t * FPS
        m = np.asarray(gear.GetLocalTransformation(float(key)))
        world = offsets @ m[:3, :3] + m[3, :3]
        body = dict(zip(local, world))
        body["ball"] = ball_position(shot, key)
        positions = {k: (v - origin)[[0, 2, 1]] for k, v in body.items()}
        return positions, (normal @ m[:3, :3])[[0, 2, 1]]

    return shot, pose


def row(index, sample, time, shot, pose, camera):
    points, normal = pose(time)
    px, depth = project(camera, list(points.values()))
    size = np.array([camera["width"], camera["height"]])
    values = dict(frame=index, sample=sample, t_s=time, key=shot["impact"] + time * FPS)
    for i, (name, xyz) in enumerate(points.items()):
        for axis, x in zip("xyz", xyz):
            values[f"{name}_{axis}_m"] = x
        values[name + "_u_px"], values[name + "_v_px"] = px[i]
        values[name + "_in_frame"] = int(np.all((px[i] >= -0.5) & (px[i] < size - 0.5)))
        if name == "ball":
            values["ball_diameter_paraxial_px"] = (
                2 * camera["focal"] * BALL_RADIUS / depth[i]
            )
    for axis, n in zip("xyz", normal):
        values[f"normal_{axis}"] = n
    values["face_deg"], values["dynamic_loft_deg"] = angles(normal)
    before, after = (pose(time + i / FPS)[0]["clubhead"] for i in (-1, 1))
    velocity = (after - before) * (FPS / 2)
    values["path_deg"], values["attack_deg"] = angles(velocity)
    launch = np.array(shot["velocity_mps"])[[0, 2, 1]]
    ball = launch - [0, 0, 9.81 * time] if time >= 0 else np.zeros(3)
    for name, vec in (("clubhead", velocity), ("ball", ball)):
        values[f"{name}_speed_mps"] = np.linalg.norm(vec)
        for axis, x in zip("xyz", vec):
            values[f"{name}_v{axis}_mps"] = x
    return values


def export(study, plan, output):
    if (plan["fps"], plan["frames"], plan["impact_index"]) != (FPS, 2 * MID + 1, MID):
        raise ValueError("Expected 25 frames at 240 Hz with impact at index 12")
    shot, pose = scene(study)
    frames, samples = clock(plan["offsets_s"])
    camera = plan["camera"]
    if (camera["width"], camera["height"]) != SIZE:
        raise ValueError("The overlay needs the landscape camera")
    centers = [row(i, -1, t, shot, pose, camera) for i, t in enumerate(frames)]
    sharp = [
        row(i, j, samples[i, j], shot, pose, camera)
        for i, j in np.ndindex(samples.shape)
    ]
    output.mkdir(parents=True, exist_ok=True)
    for filename, data in (("labels.csv", centers), ("samples.csv", sharp)):
        with (output / filename).open("x", newline="") as f:
            writer = csv.DictWriter(f, fieldnames=list(data[0]))
            writer.writeheader()
            writer.writerows(data)
    metadata = dict(
        role="Synthetic reference only. All variants share one modeled strike.",
        frame_count=len(frames),
        fps=FPS,
        impact_frame=MID,
        clock="Zero-based frames. Seconds from contact. Sample -1 is the frame centre. Other indices refer to offsets_s.",
        camera=camera,
        offsets_s=plan["offsets_s"],
        world="Origin on mat below resting ball. X downrange, Y right, Z up, metres.",
        projection="Pinhole at integer pixel centres from top left, u right, v down. In frame tests centre only. Diameter uses focal times physical diameter divided by depth.",
        visibility="No occlusion inference. Points describe sharp geometry before lens effects, shutter integration and compression. Centre positions can be obscured or offset from blurred pixels.",
        club="Clubhead is groove centroid. Grip is USD handle origin. Butt to hosel spans the shaft assembly. Grip end is the lower rubber edge.",
        delivery="Clubhead velocity uses a centred difference over +/- one frame. Path and attack are velocity azimuth and elevation. Face and dynamic loft are outward normal azimuth and elevation. Positive right and up in degrees.",
        ball="Stationary until contact. Velocity at contact uses the launch immediately after collision. Launch input followed by gravity alone.",
        spin_rpm=None,
        ball_diameter_m=2 * BALL_RADIUS,
    )
    with (output / "metadata.json").open("x") as f:
        json.dump(metadata, f, indent=2, allow_nan=False)
    return centers


def review(rows, clip, output):
    """Render a clean RGB crop alongside the nominal projected centre landmarks."""
    from PIL import Image, ImageDraw, ImageFont

    data = subprocess.check_output(
        [
            "ffmpeg",
            "-v",
            "error",
            "-threads",
            "1",
            "-i",
            str(clip),
            "-frames:v",
            str(len(rows) + 1),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ]
    )
    frames = np.frombuffer(data, np.uint8).reshape(len(rows), SIZE[1], SIZE[0], 3)
    width, height = 1440, 738
    rgb = "#f4f7fa"
    club, ball = "#71f6d2", "#ffd470"
    gray = "#bcc9d5"
    dark = "#101a24"

    def font(size, bold=False):
        for family in (
            ("Arial Bold.ttf", "DejaVuSans-Bold.ttf")
            if bold
            else ("Arial.ttf", "DejaVuSans.ttf")
        ):
            try:
                return ImageFont.truetype(family, size)
            except OSError:
                continue
        return ImageFont.load_default(size=size)

    large, small, number = font(30, True), font(21), font(32, True)

    def panel(frame, r):
        im = Image.new("RGB", (width, height), dark)
        d = ImageDraw.Draw(im)
        ms = round(r["t_s"] * 1000, 1)
        d.text((24, 38), "Dimple    /    7-iron", fill=rgb, font=large, anchor="lm")
        d.text((383, 38), "Ball centre", fill=ball, font=small, anchor="lm")
        d.text((547, 38), "Clubface centre", fill=club, font=small, anchor="lm")
        stamp = f"{ms:+.1f} ms" if ms else "Impact"
        d.text((934, 38), stamp, fill=rgb, font=large, anchor="rm")
        d.text((986, 38), "Camera crop    /    3×", fill=gray, font=small, anchor="lm")
        image = Image.fromarray(frame)

        def pt(k):
            return r[k + "_u_px"], r[k + "_v_px"]

        x, y = pt("ball")
        u, v = pt("clubhead")
        # Follow the ball, but keep the crop inside the original analysis raster.
        left = min(max(round(x) - 80, 0), 800)
        top = min(max(round(y) - 90, 0), 360)
        crop = image.crop((left, top, left + 160, top + 180))
        im.paste(crop.resize((480, 540), Image.Resampling.BICUBIC), (960, 78))
        g = ImageDraw.Draw(image)
        g.line([pt("butt"), pt("hosel")], fill=dark, width=4)
        g.line([pt("butt"), pt("hosel")], fill=club, width=2)
        radius = r["ball_diameter_paraxial_px"] / 2 + 4
        for xx, yy, size, c in [(x, y, radius, ball), (u, v, 3, club)]:
            g.ellipse(
                (xx - size - 1, yy - size - 1, xx + size + 1, yy + size + 1),
                outline=dark,
                width=4,
            )
            g.ellipse((xx - size, yy - size, xx + size, yy + size), outline=c, width=2)
        im.paste(image, (0, 78))
        d.line((960, 78, 960, 618), fill=dark, width=2)
        for j, (title, key, unit, color) in enumerate(
            [
                ("Ball speed", "ball_speed_mps", " m/s", ball),
                ("Club speed", "clubhead_speed_mps", " m/s", club),
                ("Club path", "path_deg", "°", rgb),
                ("Attack", "attack_deg", "°", rgb),
                ("Face angle", "face_deg", "°", rgb),
                ("Dynamic loft", "dynamic_loft_deg", "°", rgb),
            ]
        ):
            d.text((24 + j * 238, 654), title, fill=gray, font=small, anchor="lm")
            d.text(
                (24 + j * 238, 697),
                f"{r[key]:.1f}{unit}",
                fill=color,
                font=number,
                anchor="lm",
            )
        return im

    with subprocess.Popen(
        [
            "ffmpeg",
            "-v",
            "error",
            "-n",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            f"{width}x{height}",
            "-framerate",
            "6",
            "-i",
            "-",
            "-an",
            "-vcodec",
            "libx264",
            "-threads",
            "2",
            "-crf",
            "16",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
            str(output / "Overlay.mp4"),
        ],
        stdin=subprocess.PIPE,
    ) as proc:
        with proc.stdin:
            for pixels, r in zip(frames, rows, strict=True):
                image = panel(pixels, r)
                if r["frame"] == MID:
                    image.save(output / "Impact.jpg", quality=96, subsampling=0)
                raw = image.tobytes()
                for _ in range(7 if r["frame"] == MID else 1):
                    proc.stdin.write(raw)
        if proc.wait():
            raise RuntimeError("Could not encode the projected landmarks")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("study", "plan", "output"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--clip", type=Path)
    args = parser.parse_args()
    rows = export(args.study, json.loads(args.plan.read_text()), args.output)
    if args.clip:
        review(rows, args.clip, args.output)
