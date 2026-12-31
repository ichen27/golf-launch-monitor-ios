"""Render shared engine events into blind Dimple replay folders and separate truth."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
import math
import subprocess
from dataclasses import dataclass
from pathlib import Path

import numpy as np

from flight import RADIUS
from vision.omni_equipment import tee_height
from vision.scene import Camera, Renderer, unit
from vision.shot_matrix import ENGINE_CLUBS, MatrixSwing

WIDTH, HEIGHT = 1920, 1080
CLOCK = 60_000
SPLITS = ("train", "dev", "test")
LAUNCH = ("speed", "loft", "direction", "spin", "axis")
DELIVERY = ("clubSpeed", "dynamicLoft", "path", "face", "attack", "side", "height")


def digest(*items):
    payload = json.dumps(items, sort_keys=True, allow_nan=False, separators=(",", ":"))
    return hashlib.sha256(payload.encode()).hexdigest()


def club_name(label):
    key = label.lower().strip().replace(" ", "")
    for long, short in (
        ("wood", "w"),
        ("hybrid", "h"),
        ("iron", "i"),
        ("pitchingwedge", "pw"),
        ("gapwedge", "gw"),
        ("sandwedge", "sw"),
        ("lobwedge", "lw"),
    ):
        key = key.replace(long, short)
    table = {name.lower(): name for name in ENGINE_CLUBS}
    if key not in table:
        raise ValueError(f"Unsupported club {label}")
    return table[key]


def native_club(label):
    """Swift ClubImpact.headMass uses picker spelling and case."""
    name = club_name(label)
    if ENGINE_CLUBS[name].family in ("wood", "iron", "hybrid"):
        return f"{name[:-1]} {ENGINE_CLUBS[name].family}"
    if name.endswith("°") and name[:2] in ("PW", "GW", "SW", "LW"):
        return f"{name[:2]} {name[2:]}"
    return name


def event_tee(event):
    """Return the declared gap in metres, keeping legacy free-camera inputs."""
    config = event.get("config", {})
    if "teeMM" not in event and "teeMM" not in config:
        return None
    if "teeMM" not in event:
        raise ValueError("Missing event teeMM")
    club = club_name(event["club"])
    height = tee_height(club, {"tee_mm": event["teeMM"]})
    if "teeMM" in config and tee_height(club, {"tee_mm": config["teeMM"]}) != height:
        raise ValueError("Event and flight tee height mismatch")
    return height


def read_events(path):
    """Preflight the entire split plan before writing a single movie."""
    ids, groups, events = set(), {}, []
    with path.open() as src:
        for line in src:
            e = json.loads(line)
            split = e["split"]
            if split not in SPLITS or not e["id"] or e["id"] in ids:
                raise ValueError(f"Invalid split or duplicate ID {e['id']}")
            ids.add(e["id"])
            club = club_name(e["club"])
            event_tee(e)
            delivery = [float(e["delivery"][key]) for key in DELIVERY]
            launch = [float(e["launch"][key]) for key in LAUNCH]
            route = np.asarray(e["path"], dtype=float)
            if (
                route.ndim != 2
                or route.shape[1] != 5
                or len(route) < 2
                or not np.isfinite(route).all()
                or not np.allclose(route[0, :4], 0)
                or np.any(np.diff(route[:, 0]) <= 0)
                or not np.isfinite(delivery + launch).all()
                or delivery[0] <= 0
                or launch[0] <= 0
                or launch[3] < 0
            ):
                raise ValueError(f"Invalid trajectory or launch in {e['id']}")
            for group in (
                digest("family", e.get("family", e["id"])),
                digest("strike", club, [round(x, 7) or 0 for x in delivery + launch]),
            ):
                if groups.setdefault(group, split) != split:
                    raise ValueError(f"Shot family crosses splits at {e['id']}")
            events.append(e)
    if not events:
        raise ValueError("No events")
    return events


@dataclass(frozen=True)
class Profile:
    calibration: dict
    capture: dict
    ticks: list[int]
    source: str


def synthetic_profile():
    cal = dict(
        ball=dict(x=525.0, y=333.0),
        target=dict(x=636.0, y=171.0),
        focal=680.0,
        height=0.9,
        up=[0.0, 0.94, -0.34117444],
        tee=0.0,
        k1=0.0,
        readout=0.0,
    )
    capture = dict(width=WIDTH, height=HEIGHT, fps=240, exposure=0.001, iso=3200)
    return Profile(cal, capture, list(range(0, CLOCK, 250)), "synthetic")


def verify(path, ticks, *, width=WIDTH, height=HEIGHT):
    data = json.loads(
        subprocess.check_output(
            [
                "ffprobe",
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=codec_name,width,height,time_base,pix_fmt,profile,has_b_frames:packet=pts",
                "-of",
                "json",
                path,
            ]
        )
    )
    stream = data["streams"][0]
    expected = dict(
        codec_name="h264",
        profile="High",
        width=width,
        height=height,
        time_base="1/60000",
        pix_fmt="yuv420p",
        has_b_frames=0,
    )
    if any(stream.get(key) != val for key, val in expected.items()):
        raise ValueError(f"Video format mismatch in {path}: {stream}")
    pts = [int(packet["pts"]) for packet in data["packets"]]
    if pts != ticks:
        raise ValueError(f"Frame timing mismatch in {path}")


def read_profile(record):
    """Only the acquisition parameters, setup, and PTS enter the renderer."""
    raw = record["calibration"]
    cal = {key: raw[key] for key in ("focal", "height", "up", "tee", "k1", "readout")}
    for key in ("ball", "target"):
        cal[key] = {k: raw[key][k] for k in ("x", "y")}
    cap = {
        key: record["capture"][key]
        for key in ("width", "height", "fps", "exposure", "iso")
    }
    ticks = [round(t * CLOCK) for t in record["analysis"]["times"]]
    if (
        record["capture"].get("demo")
        or record["capture"].get("camera") != "Back Camera"
        or raw.get("foam")
        or raw.get("screenEdge")
        or raw.get("matStart")
        or (cap["width"], cap["height"], cap["fps"]) != (WIDTH, HEIGHT, 240)
        or not 0 < cap["exposure"] <= 1 / 240
        or not 0 < cap["iso"] < 65536
        or cal["k1"] != 0
        or len(ticks) < 120
        or ticks[0] != 0
        or min(np.diff(ticks)) <= 0
    ):
        raise ValueError("Expected a calibrated rear-camera Dimple 1080p240 recording")
    return Profile(cal, cap, ticks, "recording")


def profiles(root, sequences):
    if not root:
        if sequences:
            raise ValueError("Use --sequences with --phone-dir")
        return [synthetic_profile()]
    found = {}
    for path in sorted((root / "phone-shots").glob("*.json")):
        record = json.loads(path.read_text())
        sequence = record.get("sequence")
        if sequence is None or (sequences and sequence not in sequences):
            continue
        if sequence in found:
            raise ValueError("Duplicate sequence in this capture export")
        profile = read_profile(record)
        verify(root / "clips" / f"{sequence}.mov", profile.ticks)
        found[sequence] = profile
    if not found or sequences and set(sequences) != set(found):
        raise ValueError("Missing phone shots or requested sequences")
    return [found[k] for k in (sequences or sorted(found))]


def allocate(cameras, events):
    """Never reuse an input recording in two splits."""
    splits = [s for s in SPLITS if any(e["split"] == s for e in events)]
    if cameras[0].source == "synthetic":
        return {s: cameras for s in splits}
    if len(cameras) < len(splits) or len(
        {digest(c.calibration, c.capture, c.ticks) for c in cameras}
    ) != len(cameras):
        raise ValueError("Use unique recordings and at least one per split")
    return {s: cameras[i :: len(splits)] for i, s in enumerate(splits)}


class Sensor(Camera):
    """Dimple's level/aim solution including the measured camera roll."""

    def __init__(self, cal):
        up = unit(np.array(cal["up"], dtype=float))

        def floor_ray(point, height):
            ray = np.array([point["x"] - 479.5, 269.5 - point["y"], cal["focal"]])
            if ray @ up >= 0 or height <= 0:
                raise ValueError("Expected a point on the ground below the camera")
            return -height * ray / (ray @ up)

        ball_height = cal["tee"] + RADIUS
        center = floor_ray(cal["ball"], cal["height"] - ball_height)
        target = floor_ray(cal["target"], cal["height"])
        delta = target - center + ball_height * up
        if np.linalg.norm(delta) < 0.01:
            raise ValueError("Aim and ball coincide")
        forward = unit(delta)
        self.rotation = np.stack([forward, np.cross(up, forward), up])
        eye = np.array([0, 0, ball_height]) - self.rotation @ center
        super().__init__(
            eye,
            eye + self.rotation[:, 2],
            cal["focal"] * 2,
            WIDTH,
            HEIGHT,
            readout=cal["readout"],
        )

    @property
    def matrix(self):
        return self.rotation.T


class EngineSwing(MatrixSwing):
    def __init__(self, event, seed, tee, miss=False):
        club = club_name(event["club"])
        declared = event_tee(event)
        if declared is not None and not math.isclose(tee, declared, abs_tol=1e-9):
            raise ValueError("Camera and event tee height mismatch")
        d = event["delivery"]
        super().__init__(
            dict(
                seed=seed,
                club=club,
                miss=miss,
                shot=[event["launch"][k] for k in LAUNCH],
                speed=d["clubSpeed"],
                loft=d["dynamicLoft"],
                face=d["face"],
                path=d["path"],
                attack=d["attack"],
                side=d["side"],
                height=d["height"],
                loss=1.0,
                length=ENGINE_CLUBS[club].length,
                tee=tee,
                wind=0.0,
                foam=False,
                grams=45.93,
            )
        )
        # Replace MatrixSwing's benchmark flight. Interpolate the shared engine
        # directly at each shutter sample, including times between frame centers.
        self.route = np.array(event["path"], dtype=float)
        # Unity path z is clearance above the graded surface (flight.js).
        # Dimple's calibration projects into a level gravity frame. Recover
        # geometric height once, before interpolating shutter samples.
        settings = event.get("config", {}).get("settings", {})
        slope = np.array(
            [settings.get("grade", 0), settings.get("crossGrade", 0)], dtype=float
        )
        if not np.isfinite(slope).all():
            raise ValueError("Non-finite terrain slope")
        self.route[:, 3] += self.route[:, 1:3] @ slope / 100
        self.miss = miss
        self.limit = 1.8 * np.linalg.norm(self.arm) / np.linalg.norm(self.velocity)

    def head(self, t):
        # Keep the impact arc from looping back through the ball during preroll.
        return super().head(np.clip(t, -self.limit, self.limit))

    def pose(self, t):
        _, *club = super().pose(t)
        ball = self.origin.copy()
        if t > 0 and not self.miss:
            ball += np.array(
                [np.interp(t, self.route[:, 0], axis) for axis in self.route[:, 1:4].T]
            )
        return ball, *club


def pts_expression(ticks, start=0):
    """A shallow expression allows a VFR clock with occasional dropped frames."""
    if len(ticks) == 1:
        return str(ticks[0])
    mid = len(ticks) // 2
    left = pts_expression(ticks[:mid], start)
    right = pts_expression(ticks[mid:], start + mid)
    return f"if(lt(N,{start + mid}),{left},{right})"


def encode(movie, ticks, frames):
    vf = f"settb=1/{CLOCK},setpts='{pts_expression(ticks)}',format=yuv420p"
    cmd = [
        "ffmpeg",
        "-nostdin",
        "-n",
        "-v",
        "error",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-s",
        f"{WIDTH}x{HEIGHT}",
        "-r",
        "240",
        "-i",
        "-",
        "-vf",
        vf,
        "-fps_mode",
        "passthrough",
        "-enc_time_base",
        "1:60000",
        "-video_track_timescale",
        "60000",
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
        "-movflags",
        "+faststart",
        movie,
    ]
    with subprocess.Popen(cmd, stdin=subprocess.PIPE) as proc:
        for frame in frames:
            proc.stdin.write(memoryview(frame).cast("B"))
        proc.stdin.close()
        if proc.wait() != 0:
            raise RuntimeError("FFmpeg failed during H.264 export")
    verify(movie, ticks)


def impact_time(ticks, phase):
    # Median in the recording export was 56 post-impact frames. Keep impact
    # inside the native TrajectoryWindow (64.5–31.5 frames before clip end).
    # No launch estimate or contact time is copied from an individual shot.
    k = len(ticks) - 57
    return (ticks[k] + phase * (ticks[k + 1] - ticks[k])) / CLOCK


def treatment(code, cameras, readout_ms=None, marking="mixed"):
    """Hash factors separately so that club order cannot determine a camera or scene."""

    def pick(name, values):
        return values[int(digest(code, name)[:16], 16) % len(values)]

    profile = pick("camera", cameras)
    inside = pick("inside", (False, True))
    if readout_ms is None:
        scan, source = profile.calibration["readout"], "configured"
    else:
        if not readout_ms or not all(
            math.isfinite(x) and abs(x) <= 4.17 for x in readout_ms
        ):
            raise ValueError("Use finite readout hypotheses within ±4.17 ms")
        scan, source = pick("scan", readout_ms) / 1000, "simulated"
    if marking == "mixed":
        marking = pick("marking", ("plain", "dots"))
    if marking not in ("plain", "dots"):
        raise ValueError("Unknown ball marking")
    return profile, dict(
        light=pick("light", ("day", "warm", "cool", "dim", "bright", "shade")),
        color=pick("color", ("white", "yellow", "orange", "pink", "red", "lime")),
        inside=inside,
        venue=pick("venue", (0, 1, 2) if inside else (0, 3)),
        surface=0 if inside else pick("surface", (0, 2, 3)),
        clutter=pick("clutter", (0, 1, 2)),
        marking=marking,
        readoutSeconds=scan,
        readoutSource=source,
    )


def scan_projection(cam, swing, t, *, pose_index=0):
    """Pose landmark at the exposure midpoint of its own sensor row (optics.frag)."""
    center = cam.project(swing.pose(t)[pose_index])
    if cam.readout:
        for _ in range(5):
            row = np.clip((center[1] + 0.5) / cam.height, 0, 1)
            center = cam.project(swing.pose(t + cam.readout * (row - 0.5))[pose_index])
    return center


def visible_fraction(mask, diameter):
    # Each alpha value is the fraction of exposure samples in which the ball
    # was visible here. A blurred trail can touch many more pixels than a disk.
    if diameter <= 0:
        return 0.0
    return min(1.0, float(mask.sum()) / (255 * math.pi * (diameter / 2) ** 2))


def render(
    renderer,
    folder,
    event,
    profile,
    seed,
    condition,
    full=False,
    miss=False,
    *,
    scene=None,
):
    import cv2

    from vision.color_scenes import appearance

    rng = np.random.default_rng(seed)
    cal, cap = profile.calibration, profile.capture
    declared = event_tee(event)
    if declared is not None and profile.source == "synthetic":
        cal = dict(cal, tee=declared)
    cam = Sensor(cal)
    swing = EngineSwing(event, seed, cal["tee"], miss)
    club = ENGINE_CLUBS[club_name(event["club"])]
    light = ("day", "warm", "cool", "dim", "bright", "shade")[condition % 6]
    color = ("white", "white", "yellow", "orange", "white", "lime")[
        (condition + condition // 6) % 6
    ]
    inside = (condition + condition // 6) % 2 == 1
    marking = 0
    if scene:
        cam.readout = scene["readoutSeconds"]
        light, color, inside = scene["light"], scene["color"], scene["inside"]
        # The custom cap shader with no caps retains dimples without printed ink.
        marking = 3 if scene["marking"] == "dots" else 4
        renderer.program["markerCount"].value = 0
    mat = appearance(renderer, color, light, rng)
    program = renderer.program
    program["shaftLength"].value = club.length
    program["woodScale"].value = {"wood": 0.79, "hybrid": 0.67}.get(club.family, 1.0)
    program["clutterMode"].value = condition % 3
    program["venue"].value = (condition // 2) % 3
    program["surfaceKind"].value = 0 if inside else (0, 2, 3)[(condition // 2) % 3]
    if scene:
        program["clutterMode"].value = scene["clutter"]
        program["venue"].value = scene["venue"]
        program["surfaceKind"].value = scene["surface"]
    cv2.setRNGSeed(seed)
    grain = np.empty((HEIGHT, WIDTH), np.uint8)
    noise = 3 * math.sqrt(cap["iso"] / 3200) * (1.45 if light == "dim" else 1)
    ticks = profile.ticks if full else profile.ticks[-120:]
    ticks = [t - ticks[0] for t in ticks]
    # The blind input has no explicit impact label or sub-frame phase.
    phase = np.random.default_rng(seed + 1).random() if scene else rng.random()
    impact = impact_time(ticks, phase)
    margin = (cap["exposure"] + (abs(cam.readout) if scene else 0)) / 2
    if not miss and swing.route[-1, 0] < ticks[-1] / CLOCK - impact + margin:
        raise ValueError("Trajectory too short for requested recording")
    truth, visibility = [], []

    def frames():
        cached = None
        for tick in ticks:
            t = tick / CLOCK - impact
            if cached is not None and t < -swing.limit - 0.01:
                rgb, mask = cached
            else:
                rgb, mask = renderer.frame(
                    cam, swing, t, inside, seed, cap["exposure"], 5, marking=marking
                )
                cv2.GaussianBlur(rgb, (5, 5), 1.0, dst=rgb)
                if t < -swing.limit - 0.01:
                    cached = rgb, mask
            cv2.randn(grain, 128, noise)
            frame = cv2.addWeighted(
                rgb, 1, cv2.cvtColor(grain, cv2.COLOR_GRAY2RGB), 1, -128
            )
            if scene:
                center = scan_projection(cam, swing, t)
                visibility.append(visible_fraction(mask, center[2]))
            else:
                center = cam.project(swing.pose(t)[0])
            truth.append([tick, *center.tolist(), int(np.count_nonzero(mask))])
            yield frame

    folder.mkdir(parents=True, exist_ok=False)
    encode(folder / "swing.mp4", ticks, frames())
    (folder / "setup.json").write_text(
        json.dumps(
            dict(calibration=cal, club=native_club(event["club"])), allow_nan=False
        )
    )
    answer = dict(
        id=folder.name,
        event=event["id"],
        club=event["club"],
        seed=seed,
        miss=miss,
        impactSeconds=None if miss else impact,
        delivery=event["delivery"] if not miss else None,
        launch=event["launch"] if not miss else None,
        profile=profile.source,
        cameraID=digest(cal, cap, profile.ticks)[:20],
        capture=cap,
        inside=inside,
        color=color,
        light=light,
        mat=mat,
        frames=truth,
    )
    if scene:
        answer.update(
            scene,
            variant="engine-video-v2",
            split=event["split"],
            family=event.get("family", event["id"]),
            sourceVersion=event.get("version"),
            contact=event.get("contact") if not miss else None,
            visibility=visibility,
            exposureSamples=5,
        )
    return answer


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("events", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--phone-dir", type=Path)
    parser.add_argument("--sequences", type=int, nargs="+")
    parser.add_argument("--views", type=int, default=1)
    parser.add_argument(
        "--full",
        action="store_true",
        help="Use the full source clock instead of the last 120 frames",
    )
    parser.add_argument(
        "--controls", action="store_true", help="Add an independent whiff per shot"
    )
    parser.add_argument(
        "--training",
        action="store_true",
        help="Use the experimental v2 scene and visibility labels",
    )
    parser.add_argument(
        "--readout-ms",
        type=float,
        nargs="+",
        help="Signed simulated sensor scan times for v2, in milliseconds",
    )
    parser.add_argument(
        "--marking", choices=("mixed", "dots", "plain"), default="mixed"
    )
    args = parser.parse_args()
    if not args.training and (args.readout_ms is not None or args.marking != "mixed"):
        parser.error("Readout and marking experiments require --training")
    if args.views < 1:
        parser.error("Need at least one view")
    events = read_events(args.events)
    cameras = allocate(profiles(args.phone_dir, args.sequences), events)
    if args.training:
        treatment(
            "preflight", cameras[events[0]["split"]], args.readout_ms, args.marking
        )
    import cv2

    cv2.setNumThreads(1)
    renderer = Renderer(WIDTH, HEIGHT, detailed=True)
    args.output.mkdir(parents=True, exist_ok=False)
    (args.output / "answers").mkdir()
    seeds = set()
    for i, event in enumerate(events):
        split = event["split"]
        for view in range(args.views + int(args.controls)):
            miss = view == args.views
            version = "engine-video-v2" if args.training else "engine-video-v1"
            code = digest(version, event["id"], view, miss)[:20]
            seed = 12_000_000 + int(code, 16) % 4_000_000
            while seed in seeds:
                seed = 12_000_000 + (seed + 1) % 4_000_000
            seeds.add(seed)
            folder = args.output / "inputs" / split / code
            condition = i + view
            profile = cameras[split][condition % len(cameras[split])]
            scene = None
            if args.training:
                profile, scene = treatment(
                    code, cameras[split], args.readout_ms, args.marking
                )
            row = render(
                renderer,
                folder,
                event,
                profile,
                seed,
                condition,
                args.full,
                miss,
                scene=scene,
            )
            with (args.output / "answers" / f"{split}.jsonl").open("a") as f:
                print(json.dumps(row, allow_nan=False), file=f)
            print(split, code, event["club"], row["light"], profile.source, flush=True)


if __name__ == "__main__":
    main()
