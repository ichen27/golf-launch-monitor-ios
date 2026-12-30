"""Render one review-only layered Lead burst in a standalone Isaac Sim process."""

import argparse
import json
from pathlib import Path

import numpy as np

from . import dataset
from .camera import FPS, HEIGHT, WIDTH
from .source import REVISION, load

CAMERA = "/World/Lead"
START, IMPACT, END = 310, 324, 350
SIGN = np.array([1, -1, 1])


def _schedule(lead, spec):
    frames = spec["frames"]
    dataset._check(spec["camera"], frames)
    if spec["review_only"] is not True or spec["diagnostic"] != (
        spec["venue"] == "Home"
    ):
        raise ValueError("Expected a review scene with separate Home diagnostics")
    dataset._identifier(spec["clip_id"])
    dataset._split(spec["motion_id"], spec["split"])
    first = frames[0]
    offsets, weights = lead.r.omni_exposure.schedule(
        HEIGHT, first["exposure_s"], first["readout_s"], spec["samples"]
    )
    codes = IMPACT + FPS * (np.array([f["time_s"] for f in frames])[:, None] + offsets)
    if codes.min() < START or codes.max() > END:
        raise ValueError("Shutter exceeds the authored USD window")
    return codes, weights


def _validate_stage(stage, lead, spec):
    """Match the actual camera and every sampled landmark to the sidecar."""
    from pxr import UsdGeom

    tool = stage.GetPrimAtPath("/World/PlayerClip/Equipment")
    body = stage.GetPrimAtPath("/World/PlayerClip/Golfer/Skeleton")
    sphere = UsdGeom.Sphere.Get(stage, "/World/ShotBall")
    view = UsdGeom.Camera.Get(stage, CAMERA)
    if (
        stage.GetCompositionErrors()
        or stage.GetTimeCodesPerSecond() != FPS
        or stage.GetFramesPerSecond() != FPS
        or stage.GetStartTimeCode() != START
        or stage.GetEndTimeCode() != END
        or UsdGeom.GetStageUpAxis(stage) != UsdGeom.Tokens.z
        or UsdGeom.GetStageMetersPerUnit(stage) != 1
        or not view
        or not tool
        or not body
        or not sphere
        or not body.IsActive()
        or not tool.IsActive()
        or abs(sphere.GetRadiusAttr().Get() - lead.r.RADIUS) > 1e-8
    ):
        raise ValueError("Incomplete Lead stage or incompatible animation clock")
    position = sphere.GetPrim().GetAttribute("xformOp:translate")
    origin = np.array(position.Get(START)) - SIGN * spec["frames"][0]["ball_m"]
    cam = spec["camera"]
    mount, focal = lead.r.app_rtx.sensor_pose(
        dict(cam, width=1920, height=1080, focal=2 * cam["focal"]), origin
    )
    if (
        abs(origin[2]) > 1e-6
        or not np.allclose(view.GetLocalTransformation(), mount, atol=1e-6, rtol=0)
        or not np.isclose(view.GetFocalLengthAttr().Get(), focal)
        or view.GetHorizontalApertureAttr().Get() != 36.0
        or view.GetVerticalApertureAttr().Get() != 20.25
    ):
        raise ValueError("Lead transform or focal length differs from camera metadata")
    club = {"tsi3": "Driver", "stealth_plus": "Driver", "pro241": "7i"}[spec["head"]]
    face = np.array([*json.loads(lead.FACE_TABLE.read_text())[club], 1.0])
    for frame in spec["frames"]:
        tick = IMPACT + FPS * frame["club_row_s"]
        tool_matrix = UsdGeom.XformCache(tick).GetLocalToWorldTransform(tool)
        head = (face @ np.asarray(tool_matrix))[:3]
        ball = np.asarray(position.Get(IMPACT + FPS * frame["ball_row_s"]))
        if (
            np.linalg.norm(head - origin - SIGN * frame["club_m"]) > 1e-6
            or np.linalg.norm(ball - origin - SIGN * frame["ball_m"]) > 1e-6
        ):
            raise ValueError("USD landmark differs from row-time label")


def _spec(folder):
    book = json.loads((folder.parent.parent / "collection.json").read_text())
    descriptor = folder / "scene.json"
    spec = json.loads(descriptor.read_text())
    expected = dict(
        id=folder.name,
        motion=spec["motion_id"],
        split=spec["split"],
        diagnostic=spec["diagnostic"],
        sha256=dataset._digest(descriptor),
    )
    if (
        book["schema"] != "dimple-lead-collection-v1"
        or book["review_only"] is not True
        or book["reference"] != REVISION
        or book["plan_sha256"] != spec["plan_sha256"]
        or book["model_sha256"] != spec["model_sha256"]
        or [c for c in book["cases"] if c["id"] == folder.name] != [expected]
        or spec["schema"] != "dimple-lead-stage-v1"
        or spec["clip_id"] != folder.name
        or spec["trajectory_sha256"] != dataset._digest(folder / "trajectory.json")
    ):
        raise ValueError("Scene does not match the review collection")
    return spec


def check(folder, lead):
    """Composition and coordinate checks can run with OpenUSD alone."""
    from pxr import Usd

    spec = _spec(folder)
    path = (folder / "scene.usda").resolve()
    if spec["stage_sha256"] != dataset._digest(path):
        raise ValueError("Changed USD layer")
    _schedule(lead, spec)
    source = Usd.Stage.Open(str(path))
    _validate_stage(source, lead, spec)
    return spec, source


def capture(lead, spec, out, sample):
    """Integrate full frames with row-dependent weights. No tracking annotations."""
    codes, weights = _schedule(lead, spec)
    # The light multiplier is already authored. Apply the pinned sensor noise once.
    noise = np.random.default_rng(spec["seed"]).uniform(0.45, 1.55) * min(
        3, 1 / np.sqrt(spec["level"])
    )
    sensor = dict(seed=spec["seed"], read_noise=noise, shot_noise=0.018 * noise)
    images = []
    previous = None
    moving = False
    for i, row in enumerate(codes):
        sharp = [sample(float(t)) for t in row]
        rgb = lead.r.omni_exposure.integrate(sharp, weights)
        if previous is not None and not np.array_equal(rgb, previous):
            moving = True
        previous = rgb
        images.append(lead.sweep.sensor_luma(rgb, sensor, "lead", i))
    if not moving:
        raise RuntimeError("Repeated image for every timestamp")
    # RGB alone cannot confirm anatomical visibility or resolve club/ball overlap.
    frames = []
    for frame in spec["frames"]:
        f = frame.copy()
        for name in ("ball", "club"):
            f[name + "_visible"] = None if f[name + "_in_frame"] else False
            f[name + "_target"] = False
        frames.append(f)
    return dataset.write_clip(
        out,
        spec["clip_id"],
        spec["motion_id"],
        spec["split"],
        np.stack(images),
        frames,
        spec["camera"],
        diagnostic=spec["diagnostic"],
        renderer=dict(
            mode="PathTracing",
            source=REVISION,
            samples=spec["samples"],
            seed=spec["seed"],
            stage_sha256=spec["stage_sha256"],
        ),
    )


def run(app, folder, out, lead):
    import carb.settings
    import omni.replicator.core as rep
    import omni.timeline
    import omni.usd
    from pxr import UsdGeom

    spec, source = check(folder, lead)
    if (out / spec["clip_id"]).exists():
        raise FileExistsError("Refusing to overwrite an existing review clip")
    cfg = carb.settings.get_settings()
    cfg.set("/rtx/rendermode", "PathTracing")
    cfg.set("/rtx/pathtracing/spp", 2)
    cfg.set("/rtx/pathtracing/totalSpp", 2)
    cfg.set("/rtx/post/motionblur/enabled", False)
    cfg.set("/rtx/domeLight/visibleInPrimaryRay", True)
    # Writable scratch layer receives render products, preserving the input.
    stage = omni.usd.get_context().get_stage()
    stage.SetTimeCodesPerSecond(FPS)
    stage.SetFramesPerSecond(FPS)
    stage.SetStartTimeCode(START)
    stage.SetEndTimeCode(END)
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    stage.GetRootLayer().subLayerPaths = [source.GetRootLayer().identifier]
    _validate_stage(stage, lead, spec)
    timeline = omni.timeline.get_timeline_interface()
    timeline.pause()
    product = rep.create.render_product(CAMERA, (WIDTH, HEIGHT))
    reader = rep.AnnotatorRegistry.get_annotator("rgb")
    reader.attach([product])
    try:
        timeline.set_current_time(START / FPS)
        timeline.commit()
        for _ in range(90):
            app.update()
        first = True

        def sample(tick):
            nonlocal first
            timeline.set_current_time(tick / FPS)
            timeline.commit()
            app.update()
            rgb = lead.r.render(rep, app, {"lead": (product, reader)}, first)["lead"]
            first = False
            if abs(timeline.get_current_time() * FPS - tick) > 0.001:
                raise RuntimeError("Replicator advanced the authored clock")
            return rgb

        return capture(lead, spec, out, sample)
    finally:
        reader.detach([product])
        product.destroy()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scene", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--source", required=True, type=Path)
    parser.add_argument("--check-only", action="store_true")
    args = parser.parse_args()
    lead = load(args.source)
    folder, out = args.scene.resolve(), args.output.resolve()
    if args.check_only:
        spec, _ = check(folder, lead)
        print("Checked", spec["clip_id"])
        return
    from isaacsim import SimulationApp

    app = SimulationApp(
        dict(
            headless=True,
            width=WIDTH,
            height=HEIGHT,
            renderer="PathTracing",
            samples_per_pixel_per_frame=2,
            denoiser=True,
            multi_gpu=False,
            anti_aliasing=0,
            extra_args=["--/rtx/post/motionblur/enabled=false"],
        )
    )
    try:
        print(run(app, folder, out, lead))
    finally:
        app.close()


if __name__ == "__main__":
    main()
