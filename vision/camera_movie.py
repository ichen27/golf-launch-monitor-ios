"""Create timestamp-preserving Dimple movies and matching detector inputs."""

import argparse
import json
import subprocess
from pathlib import Path

import numpy as np

from .app_shutter import plan, projected
from .omni_eval import require_receipt
from .phone_response import apply_response, fit_response
from .temporal_real import crop_box, decode, digest


def load(path):
    return json.loads(path.read_text())


def save(path, item):
    with path.open("x") as f:
        json.dump(item, f, indent=2, allow_nan=False)


def cameras(behind, trail, scenes, behind_rest, trail_rest):
    """Pass camera and time samples only. Keep source identifiers on the host."""
    out = {}
    for view, record, last in [
        ("behind", behind, behind_rest),
        ("trail", trail, trail_rest),
    ]:
        if (
            record["view"] != view
            or record["rotation_deg"] != (-90 if view == "behind" else 0)
            or record["timescale"] != 60000
            or record["fps"] != 240
            or record["tee_m"] != 0
        ):
            raise ValueError(
                "This stage requires a ground-level shot and Dimple's 240 Hz mode"
            )
        data = {
            k: record[k]
            for k in (
                "camera",
                "pts",
                "timescale",
                "exposure_s",
                "readout_s",
                "rotation_deg",
                "iso",
            )
        }
        out[view] = dict(
            **data,
            last_rest=last,
            observed=True,
            source_view=view,
            clock_source="original_mov_pts",
        )
        plan(out[view], 1, 1)
    lead = dict(scenes["cameras"]["lead"])
    if [lead["width"], lead["height"]] != [960, 540]:
        raise ValueError("Unexpected nominal Lead geometry")
    lead.update(width=1920, height=1080, focal=2 * lead["focal"])
    out["lead"] = dict(out["trail"], camera=lead, observed=False)
    return out


def audit_movie(movie, view, stamps):
    """Reject retiming, non-native raster, B frames, sound and a wrong display transform."""
    raw = json.loads(
        subprocess.check_output(
            [
                "ffprobe",
                "-loglevel",
                "error",
                "-show_streams",
                "-show_packets",
                "-show_entries",
                "packet=pts,flags",
                "-of",
                "json",
                str(movie),
            ]
        )
    )
    if len(raw["streams"]) != 1:
        raise ValueError("Expected a single silent video track")
    s = raw["streams"][0]
    rotation = next(
        (v["rotation"] for v in s.get("side_data_list", []) if "rotation" in v), 0
    )
    pts = [int(p["pts"]) for p in raw["packets"]]
    keys = [i for i, p in enumerate(raw["packets"]) if "K" in p["flags"]]
    if (
        s["codec_name"] != "h264"
        or s["width"] != 1920
        or s["height"] != 1080
        or s["has_b_frames"]
        or s["pix_fmt"] != "yuv420p"
        or s["time_base"] != "1/60000"
        or rotation != (-90 if view == "behind" else 0)
        or pts != stamps
        or not keys
        or keys[0] != 0
        or max(np.diff([*keys, len(pts)])) > 60
    ):
        raise ValueError("Output diverges from original capture settings")
    return dict(
        format={
            k: s.get(k)
            for k in (
                "profile",
                "level",
                "codec_name",
                "pix_fmt",
                "width",
                "height",
                "time_base",
                "color_space",
                "color_range",
                "color_transfer",
                "color_primaries",
                "has_b_frames",
                "bit_rate",
            )
        },
        rotation_deg=rotation,
        frames=len(pts),
        keyframes=keys,
        clock_verified=True,
        gaps_after=np.flatnonzero(np.diff(pts) > 375).tolist(),
        sha256=digest(movie),
    )


def video_frames(path, view, records, target, seed):
    """Apply a fixed measured response after integrating the shutter in Isaac."""
    import cv2

    def frame(r):
        f = path / view / ("%04d.png" % r["index"])
        bgr = cv2.imread(str(f), cv2.IMREAD_COLOR)
        if bgr is None or bgr.shape != (1080, 1920, 3):
            raise ValueError(f"Bad exposure {f.name}")
        return cv2.cvtColor(bgr, cv2.COLOR_BGR2RGB)

    center = records[0]["uv"][view]
    response = fit_response(frame(records[0]), center, target)
    for record in records:
        elapsed = round(record["pts"] * 240 / 60000)
        yield (
            apply_response(frame(record), response, seed=seed, frame=elapsed),
            response,
        )


def validate_render(capture, p, view):
    """Check the native clock, shutter samples and projection before encoding."""
    rows = capture["records"]
    if (
        capture["sensor_wh"] != [1920, 1080]
        or capture["contact_tick"] != 324
        or view not in capture["views"]
        or not rows
    ):
        raise ValueError("Wrong render configuration")
    before = sum(r["mid"] < 324 for r in rows)
    after = len(rows) - before
    expected = plan(p, before, after)
    scale, remainder = divmod(len(rows[0]["ticks"]), len(expected[0]["ticks"]))
    if scale < 1 or remainder:
        raise ValueError("Wrong temporal sampling density")
    if scale > 1:
        expected = plan(p, before, after, scale=scale)
    anchor = rows[0]["ball_m"]
    for i, (r, e) in enumerate(zip(rows, expected, strict=True)):
        enabled = r.get("ball_enabled", True)
        if not isinstance(enabled, bool) or (i == 0 and not enabled):
            raise ValueError("Missing ball at setup or invalid stage visibility")
        pixel = r["uv"][view]
        if enabled:
            uv = projected(
                p["camera"], r["ball_m"], anchor, allow_behind=i > 0 and pixel is None
            )
            valid = (
                pixel is None
                if uv is None
                else (
                    np.shape(pixel) == (2,)
                    and np.allclose(pixel, uv, rtol=0, atol=1e-5)
                )
            )
        else:
            valid = pixel is None
        if (
            i != r["index"]
            or r["pts"] != e["pts"]
            or not np.isclose(r["mid"], e["mid"], rtol=0, atol=1e-8)
            or np.shape(r["ticks"]) != np.shape(e["ticks"])
            or not np.allclose(r["ticks"], e["ticks"], rtol=0, atol=1e-8)
            or not valid
        ):
            raise ValueError(f"Wrong camera or shutter at frame {i}")
    return before


def movie(folder, profiles, view, target, writer, out, seed):
    import cv2

    cv2.setNumThreads(1)
    capture = load(folder / "complete.json")
    require_receipt(capture.get("scene"))
    rows = capture["records"]
    p = profiles[view]
    before = validate_render(capture, p, view)
    out.mkdir(parents=True, exist_ok=False)
    frames = video_frames(folder, view, rows, target, seed)
    rgb, response = next(frames)
    clock = out / "clock.json"
    ticks = [r["pts"] for r in rows]
    save(clock, ticks)
    result = out / (view + ".mov")
    cmd = [str(writer.resolve()), view, str(clock), str(result)]
    if view == "lead":
        cmd.append(str(out / "frames.gray"))
    setup = (np.array(rows[0]["uv"][view]) - 0.5) / 2
    crop = None
    if view != "lead":
        x, y, w = crop_box(view, setup)
        crop = np.empty((len(rows), 192, 192, 3), np.uint8)

    def write(fp, rgb, i):
        if crop is not None:
            patch = cv2.resize(
                rgb[y : y + w, x : x + w], (192, 192), interpolation=cv2.INTER_AREA
            )
            crop[i] = np.rot90(patch, -1) if view == "behind" else patch
        fp.write(rgb.tobytes())

    with subprocess.Popen(cmd, stdin=subprocess.PIPE) as proc:
        try:
            write(proc.stdin, rgb, 0)
            for i, (rgb, _) in enumerate(frames, 1):
                write(proc.stdin, rgb, i)
        finally:
            proc.stdin.close()
        if proc.wait() != 0:
            raise RuntimeError("Native video writer failed")
    summary = audit_movie(result, view, ticks)
    if view == "lead":
        if (out / "frames.gray").stat().st_size != 960 * 540 * len(rows):
            raise ValueError("Incomplete Lead luma output")
    else:
        times = np.array(ticks) / 60000
        recorded, times = decode(result, view, setup, times)
        for name, pixels in [("before_codec", crop), ("recorded", recorded)]:
            np.savez(out / (name + ".npz"), pixels=pixels, times=times)
    save(
        out / "report.json",
        dict(
            summary,
            view=view,
            seed=seed,
            derived_from_phone=p.get(
                "observed", p.get("clock_source") == "original_mov_pts"
            ),
            scene=capture["scene"],
            development_only=p.get("development_only", False),
            mount_changed=p.get("mount_changed"),
            pose_verified=p.get("pose_verified", False),
            response=response,
            readout_measured=p["readout_s"] is not None,
            acquisition_note=profile_note(view, p),
            impact_time_s=(ticks[before - 1] + ticks[before]) / 120000,
            setup_native=rows[0]["uv"][view],
            source_manifest=digest(folder / "complete.json"),
        ),
    )
    return summary


def profile_note(view, profile):
    if profile.get("development_only"):
        return "Original movie timestamps and initial camera settings. The pose at impact is unverified."
    if view == "lead":
        return "Nominal Lead geometry with borrowed Trail exposure, response and timing. MOV is a preview."
    return "The app pose and clock are replayed around a synthetic strike. No phone pixels are embedded."


def main():
    p = argparse.ArgumentParser(description=__doc__)
    cmds = p.add_subparsers(dest="action", required=True)
    a = cmds.add_parser("plan")
    a.add_argument("scenes", type=Path)
    a.add_argument("behind", type=Path)
    a.add_argument("trail", type=Path)
    a.add_argument("out", type=Path)
    a.add_argument("--last-rest", required=True, nargs=2, type=int)
    m = cmds.add_parser("encode")
    m.add_argument("folder", type=Path)
    m.add_argument("profiles", type=Path)
    m.add_argument("view", choices=("behind", "trail", "lead"))
    m.add_argument("target", type=Path)
    m.add_argument("writer", type=Path)
    m.add_argument("out", type=Path)
    m.add_argument("--seed", type=int, default=17012)
    args = p.parse_args()
    if args.action == "plan":
        save(
            args.out,
            cameras(
                load(args.behind),
                load(args.trail),
                load(args.scenes / "venues.json"),
                *args.last_rest,
            ),
        )
    else:
        print(
            movie(
                args.folder,
                load(args.profiles),
                args.view,
                load(args.target),
                args.writer,
                args.out,
                args.seed,
            )
        )


if __name__ == "__main__":
    main()
