"""Private indoor playback of a paired animation through a measured phone view.

Room building, batch diagnostics and the movie assembler need the repository. The runtime
install_phone entry point uses NumPy, OpenUSD and the portable room assets.
"""

import argparse
import json
import shutil
from pathlib import Path

import numpy as np

RADIUS = 0.04267 / 2
NATIVE = (1920, 1080)
CROP = (1280, 1080)
TAP = 0.01123
TOLERANCE_MM = 0.05
MAPS = ("Grass005_1K-JPG_Color.jpg", "Grass001_1K-JPG_NormalGL.jpg", "wood.jpg")


def _extra_details(stage):
    """Dress the two tables in the reference bay, with no photographed objects."""
    from pxr import Gf, UsdGeom, UsdShade

    def box(name, at, size, color, roll=0.0):
        shape = UsdGeom.Cube.Define(stage, "/World/" + name)
        shape.CreateSizeAttr(1.0)
        shape.AddTranslateOp().Set(Gf.Vec3d(*at))
        if roll:
            shape.AddRotateZOp().Set(roll)
        shape.AddScaleOp().Set(Gf.Vec3f(*size))
        paint = UsdShade.Material.Get(stage, "/World/Looks/" + color)
        if not paint:
            raise ValueError("Missing room material " + color)
        UsdShade.MaterialBindingAPI.Apply(shape.GetPrim()).Bind(paint)

    # Reuse only procedural clothing meshes from the games table.
    for i, (x, y, angle, scale) in enumerate(
        (
            (0.04, 1.775, 12.0, (0.91, 0.65, 0.56)),
            (0.23, 1.756, -31.0, (0.66, 0.81, 0.43)),
            (0.18, 1.648, 6.0, (0.78, 0.43, 0.37)),
        )
    ):
        cloth = UsdGeom.Mesh.Get(stage, "/World/Sweater")
        piece = UsdGeom.Mesh.Define(stage, f"/World/DeskFold{i}")
        v = np.asarray(cloth.GetPointsAttr().Get()) - np.array([2.63, 0.439, 0.724])
        piece.CreatePointsAttr((v * scale).astype("f"))
        piece.CreateFaceVertexCountsAttr(cloth.GetFaceVertexCountsAttr().Get())
        piece.CreateFaceVertexIndicesAttr(cloth.GetFaceVertexIndicesAttr().Get())
        piece.CreateDoubleSidedAttr(True)
        piece.CreateSubdivisionSchemeAttr("none")
        piece.AddTranslateOp().Set(Gf.Vec3d(x, y, 0.680 + 0.003 * i))
        piece.AddRotateZOp().Set(angle)
        UsdShade.MaterialBindingAPI.Apply(piece.GetPrim()).Bind(
            UsdShade.Material.Get(stage, "/World/Looks/Denim")
        )
    for idx, color in enumerate(("Denim", "FlaskOrange", "Vinyl")):
        box(
            f"CartonStripe{idx}",
            (2.288, -0.343, 0.201 - idx * 0.039),
            (0.004, 0.183, 0.034),
            color,
        )
    box("ContentsLabel", (2.288, 0.053, 0.144), (0.004, 0.208, 0.175), "Enamel")
    for idx in range(17):
        box(
            f"PackageBars{idx}",
            (2.285, 0.002 + 0.006 * idx, 0.142),
            (0.002, 0.002 + (idx % 3) * 0.001, 0.069),
            "Vinyl",
        )
    # Blue trim and a separate white label on the practice mat.
    box("MatPatch", (0.080, -0.193, 0.0029), (0.024, 0.048, 0.0005), "Denim", -3.0)
    for j in range(3):
        box(
            f"MatStitch{j}",
            (0.077 + 0.004 * j, -0.193, 0.00325),
            (0.001, 0.029, 0.0002),
            "Enamel",
            -3.0,
        )


def build_room(device, maps, folder, impact):
    """Build a portable Z-up room and a minimal animation descriptor."""
    from pxr import Usd, UsdGeom

    from vision.omni_stage import build_stage

    camera = device["camera"]
    phone = device["phone"]
    if (
        (camera["width"], camera["height"]) != (960, 540)
        or phone["fps"] != 240
        or phone["readout_s"] != 0
        or not 0 < phone["exposure_s"] < 1 / 240
        or not isinstance(impact, int)
        or impact < 1
    ):
        raise ValueError("Expected the reviewed indoor 240 Hz capture and strike key")
    folder = Path(folder)
    (folder / "maps").mkdir(parents=True, exist_ok=True)
    for name in MAPS:
        dest = folder / "maps" / name
        src = Path(maps) / name
        if src.resolve() != dest.resolve():
            shutil.copyfile(src, dest)
        if not dest.stat().st_size:
            raise ValueError("Empty map")
    stage = Usd.Stage.CreateNew(str(folder / "room.usdc"))
    build_stage(
        stage,
        dict(
            room=True,
            camera=camera,
            scene=dict(
                ball="orange",
                finish="satin",
                disturbance="none",
                environment="simulator",
            ),
            club="7i",
            tee=0.0,
            length=0.92627146,
        ),
    )
    # Only the imported club should appear, never the legacy demo pair.
    for name in ("Head", "Shaft"):
        stage.RemovePrim("/World/" + name)
    ball = UsdGeom.Xform.Get(stage, "/World/Ball")
    ball.ClearXformOpOrder()
    ball.AddTranslateOp().Set((0.0, 0.0, RADIUS))
    _extra_details(stage)
    stage.GetRootLayer().Save()
    config = dict(
        impact=impact,
        launch_mps=[26.0, -1.0, 11.0],
        exposure_s=phone["exposure_s"],
        frame_size=NATIVE,
        map_count=len(MAPS),
        experimental=True,
    )
    (folder / "shot.json").write_text(json.dumps(config, indent=2) + "\n")
    return config


def face_origin(grooves, frame):
    """Horizontal placement that puts the resting ball tangent to the face.

    A best-fit plane through the score lines locates the face at the key.
    Keep both golfer and club together. Neither pose nor launch is a measurement.
    """
    grooves = np.asarray(grooves, dtype=float)
    if grooves.ndim != 2 or grooves.shape[1] != 3 or len(grooves) < 3:
        raise ValueError("Missing score lines")
    center = grooves.mean(0)
    _, scale, axes = np.linalg.svd(grooves - center, full_matrices=False)
    if scale[1] < 1.0e-6 or scale[2] > 0.001:
        raise ValueError("Expected planar score lines")
    normal = axes[-1] * np.sign(axes[-1, 0])
    world = np.asarray(frame)
    target = center @ world[:3, :3] + world[3, :3]
    normal = normal @ world[:3, :3]
    # Y-up metres to the same Z-up basis used by video_club_render.prepare.
    target = target[[0, 2, 1]] * [1, -1, 1]
    normal = normal[[0, 2, 1]] * [1, -1, 1]
    if normal[0] < 0.5:
        raise ValueError("Expected an iron facing downrange")
    dz = RADIUS - target[2]
    v = normal[:2]
    return np.r_[-target[:2] - (RADIUS - dz * normal[2]) * v / (v @ v), 0.0]


def ball_position(t, velocity):
    """Illustrative short free flight, stopped well before the rear table."""
    if not np.isfinite(t) or t > 0.071:
        raise ValueError("End the comparison within the first 71 ms of flight")
    t = max(t, 0.0)
    return np.asarray(velocity) * t + [0.0, 0.0, RADIUS - 4.905 * t * t]


def install_phone(stage, folder, model, animation):
    """Install the room and return the ball update for an integer or subframe key."""
    from pxr import Gf, Usd, UsdGeom

    folder = Path(folder)
    config = json.loads((folder / "shot.json").read_text())
    impact = config["impact"]
    clip = Usd.Stage.Open(str(animation))
    fps = clip.GetTimeCodesPerSecond()
    if not 0 < impact < clip.GetEndTimeCode() or abs(fps - 30.0) > 0.1:
        raise ValueError("Expected a full 30 fps take with an indexed strike")
    equipment = UsdGeom.Xformable(clip.GetPrimAtPath("/Equipment"))
    grooves = UsdGeom.Mesh.Get(clip, "/Equipment/Head/Grooves").GetPointsAttr().Get()
    offset = face_origin(grooves, equipment.GetLocalTransformation(impact))
    UsdGeom.SetStageMetersPerUnit(stage, 1.0)
    UsdGeom.SetStageUpAxis(stage, "Z")
    world = UsdGeom.Xform.Define(stage, "/World")
    world.GetPrim().GetReferences().AddReference(str((folder / "room.usdc").resolve()))
    stage.SetDefaultPrim(world.GetPrim())
    previous = model.GetOrderedXformOps()
    translation = model.AddTranslateOp()
    translation.Set(Gf.Vec3d(*offset))
    model.SetXformOpOrder([translation, *previous])
    ball = UsdGeom.Xform.Get(stage, "/World/Ball")
    (xyz,) = ball.GetOrderedXformOps()

    def update(key):
        xyz.Set(Gf.Vec3d(*ball_position((key - impact) / fps, config["launch_mps"])))

    return update


def triangle_gap_mm(triangles, center):
    """Sphere clearance to a triangle soup, using each face, edge and corner.

    Negative distances indicate surface overlap. The calculation does not
    determine inside versus outside a closed solid.
    """
    triangles = np.asarray(triangles, dtype=float)
    center = np.asarray(center, dtype=float)
    if (
        triangles.ndim != 3
        or triangles.shape[1:] != (3, 3)
        or center.shape != (3,)
        or not np.isfinite(triangles).all()
        or not np.isfinite(center).all()
    ):
        raise ValueError("Expected finite triangle and ball coordinates")
    a, b, c = triangles.transpose(1, 0, 2)
    normal = np.cross(b - a, c - a)
    scale = (normal**2).sum(1)
    valid = scale > 1e-18
    if not valid.any():
        raise ValueError("No nondegenerate clubhead faces")
    vertices = np.array([a[valid], b[valid], c[valid]])
    normal = normal[valid]
    height = (normal * (center - vertices[0])).sum(1)
    perpendicular = height**2 / scale[valid]
    inside = np.ones(len(height), bool)
    squared = np.inf
    for i in range(3):
        start = vertices[i]
        edge = vertices[(i + 1) % 3] - start
        delta = center - start
        inside &= np.sum(np.cross(edge, delta) * normal, 1) >= 0
        t = np.clip(np.sum(edge * delta, 1) / np.sum(edge**2, 1), 0, 1)
        squared = min(squared, np.min(((delta - t[:, None] * edge) ** 2).sum(1)))
    if inside.any():
        squared = min(squared, perpendicular[inside].min())
    return float((np.sqrt(squared) - RADIUS) * 1000)


def contact_screen(stage, hit, home, launch):
    """Check the rigid head through two keys beyond estimated delivery."""
    from pxr import UsdGeom

    meshes = []
    for prim in stage.Traverse():
        if not prim.GetPath().HasPrefix("/Equipment/Head") or not prim.IsA(
            UsdGeom.Mesh
        ):
            continue
        mesh = UsdGeom.Mesh(prim)
        if mesh.GetOrderedXformOps():
            raise ValueError("Expected head points in equipment space")
        verts = np.asarray(mesh.GetPointsAttr().Get(), float)
        ids = np.asarray(mesh.GetFaceVertexIndicesAttr().Get())
        triangles = []
        start = 0
        for n in mesh.GetFaceVertexCountsAttr().Get():
            face = ids[start : start + n]
            start += n
            triangles.extend((face[0], face[i], face[i + 1]) for i in range(1, n - 1))
        meshes.append(verts[np.asarray(triangles)])
    if (
        not meshes
        or not 0 < hit <= stage.GetEndTimeCode() - 2
        or stage.GetStartTimeCode() != 0
    ):
        raise ValueError("Expected a paired take with clubhead triangles and strike")
    tri = np.vstack(meshes)
    xf = UsdGeom.Xformable(stage.GetPrimAtPath("/Equipment"))
    fps = stage.GetTimeCodesPerSecond()

    def distance(k):
        t = max(0.0, (k - hit) / fps)
        ball = np.asarray(home) + np.asarray(launch) * t - [0.0, 0.0, 4.905 * t * t]
        y_up = ball[[0, 2, 1]] * [1, 1, -1]
        transform = np.asarray(xf.GetLocalTransformation(float(k)))
        local = (y_up - transform[3, :3]) @ transform[:3, :3].T
        return triangle_gap_mm(tri, local)

    # Quarter-frame checks use USD interpolation. Include the shutter samples
    # nearest the designated contact where the speed is highest.
    times = np.r_[np.arange(0, hit + 2.01, 0.25), hit - TAP, hit + TAP]
    distances = np.array([distance(k) for k in times])
    early = np.flatnonzero(times < hit)
    nearest = int(np.argmin(distances))
    return dict(
        strike_key=hit,
        closest_key=float(times[nearest]),
        strike_gap_mm=distance(hit),
        sample_count=len(times),
        before_min_mm=float(min(distances[early])),
        after_min_mm=float(min(distances[times > hit])),
        through_previous_key_min_mm=float(min(distances[times <= hit - 1])),
        overlaps=[float(k) for k in times[distances < -TOLERANCE_MM]],
    )


# Illustrative speed (m/s) and launch (degrees) for unstaged takes. The three
# staged takes use the same positions and velocities supplied to the renderer.
PROXY_LAUNCH = {"Driver": (66, 11), "3W": (59, 14), "7i": (51, 16), "PW": (37, 26)}


def _contact_row(folder, row, views):
    import hashlib

    from pxr import Usd

    from vision.video_detail_course import course_view

    key = row["id"]
    path = folder / "animated" / (key + ".usdc")
    stage = Usd.Stage.Open(str(path))
    top, hit = int(row["top_key"]), int(row["impact_key"])
    fps = stage.GetTimeCodesPerSecond()
    if (
        int(row["frames"]) != stage.GetEndTimeCode() + 1
        or not np.isclose(float(row["fps"]), fps, atol=1e-5, rtol=0)
        or not 0 < top < hit
    ):
        raise ValueError(f"Stale animation index for {key}")
    view = views.get(key)
    if view is None:
        speed, launch = PROXY_LAUNCH[row["model"]]
        # Only the impact pose and lie determine the ball location. Use the
        # first valid camera as a placeholder for course_view's lens check.
        camera = dict(next(iter(views.values())), top=top, impact=hit)
        view = course_view(
            stage,
            camera,
            setting="tee" if row["model"] == "Driver" else "practice",
            seed=1,
            distance=10.0,
            azimuth=0.0,
            light=1.0,
            tint=[1, 1, 1],
            speed=speed,
            launch=launch,
        )
    elif (
        view["impact"] != hit
        or view["top"] != top
        or not np.isclose(view["fps"], fps, atol=1e-5, rtol=0)
    ):
        raise ValueError(f"Stale staged timing for {key}")

    home, velocity = view["ball_m"], view["velocity_mps"]
    data = contact_screen(stage, hit, home, velocity)
    times = data.pop("overlaps")
    flags = []
    if data["before_min_mm"] < -TOLERANCE_MM:
        flags.append("early_overlap")
    if abs(data["strike_gap_mm"]) > TOLERANCE_MM:
        flags.append("strike_clearance")
    if data["after_min_mm"] < -TOLERANCE_MM:
        flags.append("late_overlap")
    if data["closest_key"] != hit:
        flags.append("minimum_off_key")
    return dict(
        id=key,
        use="diagnostic_only",
        model=row["model"],
        hand=row["hand"],
        placement="staged" if key in views else "hypothetical",
        flags="|".join(flags) if flags else "clear",
        fps=fps,
        **data,
        overlap_count=len(times),
        overlap_keys=" ".join(
            f"{v:.5f}".rstrip("0").rstrip(".") for v in sorted(times)
        ),
        ball_x_m=home[0],
        ball_y_m=home[1],
        ball_z_m=home[2],
        vx_mps=velocity[0],
        vy_mps=velocity[1],
        vz_mps=velocity[2],
        stage_sha256=hashlib.sha256(path.read_bytes()).hexdigest(),
    )


def library_contact(folder, views, output):
    """Write a private, diagnostic-only screen without mutating any animation."""
    import csv
    import re

    with (folder / "index.csv").open(newline="") as stream:
        rows = list(csv.DictReader(stream))
    keys = {r["id"] for r in rows}
    if not views or len(rows) != len(keys) or not set(views) <= keys:
        raise ValueError("Expected unique clips and at least one indexed staged view")
    if any(not key or not re.fullmatch(r"[A-Za-z][A-Za-z0-9_]*", key) for key in keys):
        raise ValueError("Invalid clip identifier")
    checks = [_contact_row(folder, row, views) for row in rows]

    def count(flag):
        return sum(flag in c["flags"].split("|") for c in checks)

    n = len(checks)
    staged_ok = sum(c["id"] in views and c["flags"] == "clear" for c in checks)
    profiles = ", ".join(f"{k} {v} m/s at {a}°" for k, (v, a) in PROXY_LAUNCH.items())
    report = f"""Clubhead and ball clearance | Diagnostic only

{n} animations and {sum(c["sample_count"] for c in checks):,} sampled poses
{count("clear")} passed all sampled checks, including {staged_ok} of {len(views)} staged views.
{n - count("clear")} need review under these placement assumptions.

Flags by animation, with possible overlap between categories

- Surface overlap before the estimated strike in {count("early_overlap")}.
- Absolute gap above {TOLERANCE_MM} mm at the indexed strike in {count("strike_clearance")}.
- Surface overlap after the estimated strike in {count("late_overlap")}.
- Minimum signed clearance outside the indexed strike in {count("minimum_off_key")}.
- The largest signed gap at the indexed strike is {max(c["strike_gap_mm"] for c in checks):.3f} mm.

Staged views use the supplied course positions and velocities. For the other
{n - len(views)} takes the screen places a hypothetical ball tangent to the
score-line plane at the indexed strike. Driver shots use a 48 mm ball center
height. For other clubs, the ball rests on flat ground. Illustrative launch profiles follow.
{profiles}.

The sphere diameter is 42.67 mm. Distances are to triangulated head surfaces.
Negative clearance below -{TOLERANCE_MM} mm flags an overlap. Sampling uses quarter
keys from setup through two keys after the strike, plus ±{TAP} keys around
it. Ball motion follows the specified initial velocity and vertical gravity.
CSV positions and velocities are in the Z-up course frame.

This screen leaves every source key intact. It cannot establish continuous
clearance, real impact timing, launch physics, or agreement with a recording.
Every row is diagnostic only, including those marked clear.
"""
    output.mkdir(mode=0o700, parents=True, exist_ok=True)
    with (output / "contact.csv").open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(checks[0]))
        writer.writeheader()
        writer.writerows(checks)
    (output / "contact.txt").write_text(report)
    return report


def contact_main(args):
    parser = argparse.ArgumentParser(description=library_contact.__doc__)
    parser.add_argument("folder", type=Path, help="Paired animation library")
    parser.add_argument("views", type=Path, help="Staged course views.json")
    parser.add_argument("output", type=Path, help="Private checks directory")
    opt = parser.parse_args(args)
    print(library_contact(opt.folder, json.loads(opt.views.read_text()), opt.output))


def align(pts, device, first, hit, end, fps):
    """Map each synthetic key to the nearest real PTS at the same strike offset."""
    from vision.omni_pair import correspondence

    # Validate the full 240 Hz timing metadata including the app marker, not
    # just the number of source frames. Then pick the nearest native PTS.
    correspondence(device, pts)
    pts = np.asarray(pts, dtype=float)
    if not 0 <= first < hit < end or not np.isfinite(fps) or fps <= 0:
        raise ValueError("Invalid comparison window")
    anchor = device["timing"]["anchor_pts_s"]
    rows = []
    for key in range(first, end + 1):
        t = (key - hit) / fps
        i = int(np.argmin(np.abs(pts - anchor - t)))
        skew = 1000 * (pts[i] - anchor - t)
        if abs(skew) > 2.1 or (rows and i <= rows[-1]["real_frame"]):
            raise ValueError(f"Unavailable phone sample at key {key}")
        rows.append(
            dict(
                tick=key,
                real_frame=i,
                real_pts_s=float(pts[i]),
                delta_ms=float(skew),
                offset_ms=t * 1000,
            )
        )
    return rows


def frame_times(movie):
    import subprocess

    raw = json.loads(
        subprocess.check_output(
            [
                "ffprobe",
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height,time_base:frame=pts",
                "-of",
                "json",
                str(movie),
            ],
            timeout=50,
        )
    )
    (stream,) = raw["streams"]
    if (stream["width"], stream["height"]) != NATIVE:
        raise ValueError("The phone crop requires a landscape 1080p recording")
    num, den = map(int, stream["time_base"].split("/"))
    return np.array([row["pts"] for row in raw["frames"]]) * num / den


def integrate(images, exposure, fps):
    """Approximate one box shutter with symmetric moment-matched taps.

    The outer probes use plus and minus TAP keys around the central pose.
    Output from the renderer is already tone mapped. Invert the sRGB transfer
    for the weighted average. This cannot recover clipped highlights.
    """
    weight = (fps * exposure / TAP) ** 2 / 24
    if len(images) != 3 or not 0 < weight < 0.5 or exposure <= 0:
        raise ValueError("Use three probes bracketing a compatible shutter")
    lut = np.arange(256, dtype=np.float32) / 255
    linear = np.where(lut <= 0.04045, lut / 12.92, ((lut + 0.055) / 1.055) ** 2.4)
    x = 0.0
    for image, w in zip(images, [weight, 1.0 - 2 * weight, weight], strict=True):
        if image.dtype != np.uint8 or image.shape != images[1].shape:
            raise ValueError("Mismatched exposure probes")
        x = x + w * linear[image]
    display = np.where(x <= 0.0031308, 12.92 * x, 1.055 * x ** (1 / 2.4) - 0.055)
    return np.clip(np.rint(255 * display), 0, 255).astype(np.uint8)


def check_captures(manifest, rows, hit):
    """Verify the renderer took each expected probe for one phone swing."""
    captures = manifest["captures"]
    expected = []
    for row in rows:
        key = row["tick"]
        if hit - 4 <= key <= hit + 2:
            expected.extend(((key, key - TAP), (key, key + TAP)))
        expected.append((key, key))
    actual = [(r["frame"], r["sample"]) for r in captures]
    keys = {r["key"] for r in captures}
    if (
        manifest["venue"] != "phone"
        or (manifest["width"], manifest["height"]) != NATIVE
        or len(keys) != 1
        or len(actual) != len(expected)
        or not np.allclose(sorted(actual), sorted(expected), rtol=0, atol=1e-8)
    ):
        raise ValueError("Expected a complete phone pass including both shutter probes")
    return dict(
        clip=next(iter(keys)),
        captures=len(actual),
        renderer=manifest["renderer"],
        samples_per_pixel=manifest["spp"],
    )


def sensor_image(folder, key, hit, exposure, fps):
    from PIL import Image

    def load(parent):
        with Image.open(parent / f"{key:04d}.png") as img:
            if img.size != NATIVE or img.mode not in ("RGB", "RGBA"):
                raise ValueError("Expected a 1920 x 1080 rendered panel")
            return np.asarray(img.crop((0, 0, *CROP)).convert("RGB"))

    if hit - 4 <= key <= hit + 2:
        return integrate(
            [load(folder / "before"), load(folder), load(folder / "after")],
            exposure,
            fps,
        )
    return load(folder)


def room_levels(rgb):
    """Fixed side strips at address, excluding the central figure."""
    a = np.concatenate((rgb[:, :300], rgb[:, 980:1280]), axis=1)
    level = a @ np.array([0.2126, 0.7152, 0.0722], np.float32)
    return np.percentile(level, [5, 50, 95]).round(3)


def exposure_curve(observed, rendered):
    """Fit one synthetic exposure with a fixed white-preserving shoulder."""

    def linear(code):
        x = np.asarray(code, dtype=float) / 255
        return np.where(x <= 0.04045, x / 12.92, ((x + 0.055) / 1.055) ** 2.4)

    source, target = linear([rendered[1], observed[1]])
    if not 0 < source < 1 or not 0 < target < 1:
        raise ValueError("Exposure fitting requires usable midtones")
    gain = target * (1 - source) / (source * (1 - target))
    ev = float(np.clip(np.log2(gain), -3.5, 3.5))
    x = linear(np.arange(256))
    y = (2**ev * x) / (1 + (2**ev - 1) * x)
    display = np.where(y <= 0.0031308, 12.92 * y, 1.055 * y ** (1 / 2.4) - 0.055)
    return np.rint(255 * display).astype(np.uint8), ev


def tone_curve(observed, rendered):
    """Keep black and white fixed and limit changes to 16 display levels."""
    x = np.r_[0, rendered, 255]
    if np.min(np.diff(x)) <= 0 or np.any(np.diff(observed) < 0):
        raise ValueError("Need distinct exposure references")
    y = np.r_[0, rendered + np.clip(observed - rendered, -16.0, 16.0), 255]
    return np.interp(np.arange(256), x, y).round().astype(np.uint8)


def review_frames(rows, impact):
    first = rows[0]["tick"]
    last = rows[-1]["tick"]
    yield first, "Address", 18
    for entry in rows:
        yield entry["tick"], "1× speed", 1
    yield last, "Follow-through", 9
    for entry in rows:
        yield entry["tick"], "¼ speed", 4
    for k in range(impact - 5, last + 1):
        yield k, "⅛ speed", 8
        if k == impact:
            yield k, "Strike estimate", 32
    yield last, "Follow-through", 14


def compose(panels, key, mode, start, hit, end, fps):
    from PIL import Image, ImageDraw

    from vision import omni_pair as p

    sheet = Image.new("RGB", (p.W, p.H), p.BG)
    draw = ImageDraw.Draw(sheet)
    for x, color, label, title, detail, image in (
        (
            p.LEFT,
            p.MINT,
            "RECORDED",
            "iPhone 17",
            "Indoor iron   /   240 fps",
            panels[0],
        ),
        (
            p.RIGHT,
            p.SKY,
            "SYNTHETIC",
            "Omniverse RTX",
            "7-iron proxy   /   29.97 fps",
            panels[1],
        ),
    ):
        sheet.paste(image, (x, p.TOP))
        draw.ellipse((x + 14, 27, x + 28, 41), fill=color)
        p.caps(draw, (x + 43, 35), label, 20, color)
        p.text(draw, (x + 12, 82), title, 47, p.FG, "demi")
        p.text(draw, (x + p.PW - 16, 84), detail, 26, p.SUB, "normal", "rm")
    p.text(draw, (38, 971), mode, 36, p.FG, "demi")
    ms = round((key - hit) * 1000 / fps)
    timing = f"{ms:+,} ms".replace("-", "−") if ms else "0 ms"
    p.text(draw, (1880, 973), timing, 38, p.FG, "mono", "rm")
    x0, x1 = 420, 1500
    if mode in ("⅛ speed", "Strike estimate"):
        start = hit - 5

    def loc(k):
        return x0 + round((k - start) / (end - start) * (x1 - x0))

    pos, mark = loc(key), loc(hit)
    y = 979
    draw.rounded_rectangle((x0, y - 3, x1, y + 3), 3, fill=p.DIM)
    if pos > x0:
        draw.rounded_rectangle((x0, y - 3, pos, y + 3), 3, fill=p.MINT)
    for x in np.linspace(x0, x1, 17):
        draw.line((x, y + 9, x, y + 15), fill=p.MUTED, width=2)
    draw.line((mark, y - 16, mark, y + 14), fill=p.FG, width=3)
    p.text(draw, (mark, y - 32), "STRIKE", 19, p.MINT, "bold", "mm")
    draw.ellipse((pos - 10, y - 10, pos + 10, y + 10), fill=p.FG, outline=p.BG, width=3)
    p.text(
        draw,
        (p.W // 2, 1039),
        "Different swings aligned at estimated strike   ·   Same camera framing",
        28,
        p.SUB,
        "normal",
        "mm",
    )
    return sheet


def assemble(source, device, rows, folder, out, fps, hit):
    import subprocess

    import cv2
    from PIL import Image

    from vision import omni_pair as p
    from vision.omni_device import orange_check

    cv2.setNumThreads(1)
    source_samples = []
    sim_samples = []
    images = {}
    first, last = rows[0]["tick"], rows[-1]["tick"]
    report = dict(
        pairs=rows,
        strike_key=hit,
        fps=fps,
        frame_size=NATIVE,
        crop=CROP,
        exposure_s=device["phone"]["exposure_s"],
        shutter_tap_keys=TAP,
        integration_keys=list(range(hit - 4, hit + 3)),
        clock="nearest recorded PTS",
        training=False,
        ball_model="illustrative",
        distortion_measured=False,
        readout_measured=False,
    )
    manifest = folder.parent / "complete.json"
    report["render_pass"] = (
        check_captures(json.loads(manifest.read_text()), rows, hit)
        if manifest.is_file()
        else None
    )
    sigma = None
    for key, orig in p.recorded(source, rows, CROP):
        real = np.asarray(orig)
        rgb = sensor_image(folder, key, hit, report["exposure_s"], fps)
        if key == first:
            obs, raw = room_levels(real), room_levels(rgb)
            gain_lut, report["display_exposure_ev"] = exposure_curve(obs, raw)
            adjusted = room_levels(gain_lut[rgb])
            lut = tone_curve(obs, adjusted)[gain_lut]
        toned = lut[rgb]
        if key in (first, hit):
            tag = "address" if key == first else "strike"
            report[tag] = dict(
                edge=p.fit_edges(real, toned, sigma),
                raw_levels=room_levels(rgb).tolist(),
                corrected_levels=room_levels(toned).tolist(),
                observed_levels=room_levels(real).tolist(),
            )
            sigma = report[tag]["edge"]["sigma_px"]
        sim = p._soften(toned, sigma)
        if key < first + 4:
            for a, b in [(source_samples, real), (sim_samples, sim)]:
                a.append(cv2.resize(b, (640, 540), interpolation=cv2.INTER_AREA))
        images[key] = (
            orig.resize((p.PW, p.PH), Image.Resampling.LANCZOS),
            Image.fromarray(sim).resize((p.PW, p.PH), Image.Resampling.LANCZOS),
        )
    target = [536, 418]
    report["ball_at_half_resolution"] = dict(
        iphone=orange_check(np.stack(source_samples), target),
        render=orange_check(np.stack(sim_samples), target),
    )
    path = out / "comparison.mp4"
    cmd = [
        "ffmpeg",
        "-nostdin",
        "-v",
        "error",
        "-filter_threads",
        "1",
        "-f",
        "rawvideo",
        "-pixel_format",
        "rgb24",
        "-video_size",
        "1920x1080",
        "-framerate",
        "30000/1001",
        "-i",
        "pipe:0",
        "-map_metadata",
        "-1",
        "-an",
        "-vf",
        "scale=out_color_matrix=bt709:out_range=limited,format=yuv420p",
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-threads",
        "2",
        "-crf",
        "16",
        "-colorspace",
        "bt709",
        "-color_trc",
        "bt709",
        "-color_primaries",
        "bt709",
        "-profile:v",
        "high",
        "-movflags",
        "+faststart",
        str(path),
    ]
    count = 0
    with subprocess.Popen(cmd, stdin=subprocess.PIPE) as proc:
        for key, label, reps in review_frames(rows, hit):
            frame = compose(images[key], key, label, first, hit, last, fps)
            if label in ("Address", "Strike estimate"):
                frame.save(
                    out / ("address.jpg" if key == first else "strike.jpg"),
                    quality=95,
                    subsampling=0,
                )
            payload = frame.tobytes()
            for _ in range(reps):
                proc.stdin.write(payload)
            count += reps
        proc.stdin.close()
        if proc.wait(timeout=60):
            raise RuntimeError("Could not encode comparison")
    if len(frame_times(path)) != count:
        raise ValueError("Incomplete movie")
    report["presentation_frames"] = count
    (out / "review.json").write_text(
        json.dumps(report, indent=2, allow_nan=False) + "\n"
    )


def main():
    import sys

    if sys.argv[1:2] == ["contact"]:
        return contact_main(sys.argv[2:])
    parser = argparse.ArgumentParser(
        description=__doc__, epilog="For the batch screen run with contact --help."
    )
    parser.add_argument("device", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--hit", type=int, default=66)
    action = parser.add_mutually_exclusive_group(required=True)
    action.add_argument("--maps", type=Path)
    action.add_argument("--movie", type=Path)
    parser.add_argument("--renders", type=Path)
    args = parser.parse_args()
    data = json.loads(args.device.read_text())
    if args.output.exists():
        parser.error("Choose a new private output folder")
    args.output.mkdir(parents=True, mode=0o700)
    if args.maps:
        build_room(data, args.maps, args.output, args.hit)
    else:
        from vision.omni_pair import montage

        rate = 30000 / 1001
        rows = align(
            frame_times(args.movie), data, args.hit - 45, args.hit, args.hit + 2, rate
        )
        if args.renders is None:
            montage(args.movie, rows, args.output)
        else:
            assemble(args.movie, data, rows, args.renders, args.output, rate, args.hit)


if __name__ == "__main__":
    main()
