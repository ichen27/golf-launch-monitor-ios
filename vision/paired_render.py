"""Render Dimple's spin-pilot-v1 development events or disjoint calibration events in matched multi-view sets. No learning or fitting."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import subprocess
from concurrent.futures import ProcessPoolExecutor
from dataclasses import asdict, dataclass
from pathlib import Path
from types import SimpleNamespace

import cv2
import numpy as np

from vision.dual_data import crop_at, identifiers, setup
from vision.engine_video import LAUNCH, EngineSwing, club_name
from vision.paired_cache import CacheRenderer
from vision.scene import Camera
from vision.whole_swing import projected_ball

ROOT = Path(".")
SPLIT = "dev"
VIEWS = ["Behind", "Trail", "Lead"]


@dataclass
class Trial:
    seed: int
    group: str
    stratum: str
    club: str
    kind: str
    inside: bool
    color: str
    exposure: float
    key: str
    ordinal: int
    phase: float
    scan: float
    addressNoise: list
    family: str


def get_event(i):
    e = json.loads((ROOT / "events" / f"{i}.json").read_text())
    version = "spin-pilot-v1" if SPLIT == "dev" else "camera-accuracy-v1"
    if e["index"] != i or e["split"] != SPLIT or e["version"] != version:
        raise ValueError("Mismatched paired rendering schedule")
    return e


def plans():
    for i in range(500):
        e = get_event(i)
        for miss in [False, True] if i % 10 == 0 else [False]:
            key = identifiers(e, miss)
            g = np.random.default_rng(int(key[:15], 16))
            scan = g.uniform(0, 0.00415)
            setup("portrait", g, scan)
            indoor = bool(g.integers(2))
            exposure = g.uniform(0.00028, 0.0026 if indoor else 0.0012)
            phase = g.uniform(-1, 1)
            seed = int(g.integers(10000, 900000))
            if SPLIT != "dev":
                # Disjoint from each other, development and the reserved launch ranges.
                seed = (
                    (11_500_000 if SPLIT == "train" else 11_600_000) + 2 * i + int(miss)
                )
            yield Trial(
                seed,
                "control" if miss else "core",
                e["club"],
                club_name(e["club"]),
                e["shape"],
                indoor,
                "white",
                exposure,
                key,
                i,
                phase,
                scan,
                g.normal(0, 0.85, 2).tolist(),
                e["family"],
            )


CASES = []
r = None


def roster():
    rows = []
    for t in CASES:
        e = get_event(t.ordinal)
        rows.append(
            dict(
                id=t.key,
                seed=t.seed,
                club=t.club,
                color=t.color,
                environment="indoor" if t.inside else "outdoor",
                exposure_ms=t.exposure * 1000,
                grams=45.93,
                group=t.group,
                kind=t.kind,
                light="indoor" if t.inside else "outdoor",
                reference=None
                if t.group == "control"
                else [e["launch"][x] for x in LAUNCH[:3]],
                stratum=t.stratum,
                family=t.family,
                ordinal=t.ordinal,
                body=e["config"]["settings"]["body"],
                **({"split": SPLIT, "version": e["version"]} if SPLIT != "dev" else {}),
            )
        )
    assert len(rows) == len(set(r["id"] for r in rows)) == 550
    save(ROOT / "roster.json", rows)


def scene_spec(r, t):
    e = get_event(t.ordinal)
    d = e["delivery"]
    tee = 0.035 if t.club == "Driver" else 0.0
    sw = EngineSwing(e, t.seed, tee, t.group == "control")
    s = dict(
        seed=t.seed,
        club=t.club,
        kind=t.kind,
        tee=tee,
        shot=[e["launch"][k] for k in LAUNCH],
        speed=d["clubSpeed"],
        loss=1.0,
        path=d["path"],
        face=d["face"],
        attack=d["attack"],
        height=d["height"],
        side=d["side"],
        loft=d["dynamicLoft"],
        miss=t.group == "control",
    )
    r.program["venue"].value = 2 if t.inside else 0
    r.program["clutterMode"].value = 1
    p = SimpleNamespace(
        scan=t.scan,
        phase=t.phase,
        quality=88,
        marking=4,
        light="indoor" if t.inside else "outdoor",
        key=t.key,
    )
    return s, sw, p


def station(view, sw, p):
    rng = np.random.default_rng(int(p.key[:15], 16))
    scan = rng.uniform(0, 0.00415)
    assert scan == p.scan
    if view == "Lead":
        a = np.radians(58.0)
        return Camera(
            np.array([0.4, 1.9 * np.cos(a), 1.9 * np.sin(a)]) + sw.origin,
            np.array([0.4, 0.0, 0.0]) + sw.origin,
            750.0,
            readout=p.scan,
        )
    return setup("portrait" if view == "Behind" else "horizontal", rng, scan)


def jsonval(value):
    if isinstance(value, np.ndarray):
        return value.tolist()
    if isinstance(value, np.generic):
        return value.item()
    raise TypeError(value)


def save(path, obj):
    path.write_text(json.dumps(obj, default=jsonval, allow_nan=False))


def jpg(rgb, p):
    return cv2.imencode(
        ".jpg",
        cv2.cvtColor(rgb, cv2.COLOR_RGB2BGR),
        [cv2.IMWRITE_JPEG_QUALITY, p.quality],
    )[1]


def frame(r, cam, sw, sec, t, p, off):
    return r.frame(
        cam, sw, sec, t.inside, t.seed, t.exposure, 3, crop=off, marking=p.marking
    )


def render(idx):
    global r
    cv2.setNumThreads(1)
    if r is None:
        r = CacheRenderer()
    folder = ROOT / ("short" if SHORT else "data") / f"{idx:03d}"
    folder.mkdir(exist_ok=True, parents=True)
    if (folder / "truth.json").exists():
        raise FileExistsError(folder)
    t = CASES[idx]
    if SHORT:
        from dataclasses import replace

        t = replace(t, exposure=1 / 6000)
    s, sw, p = scene_spec(r, t)
    end = 22
    truth = dict(
        index=idx, trial=asdict(t), settings=vars(p), spec=s, end=end, views={}
    )
    jitter = np.array(t.addressNoise)
    for view in ["Lead"] if SHORT else VIEWS:
        cam = station(view, sw, p)
        xy = cam.project(sw.origin)[:2]
        tap = xy + jitter
        offset = crop_at(cam, tap)
        origin = offset if view == "Behind" else np.array([0, 0])
        r.setupcam(cam, sw, t, origin)

        def pixel(xyz):
            x, y, _ = cam.project(xyz)
            return dict(x=x, y=y)

        start = {"Behind": -6, "Trail": -35, "Lead": -24}[view]
        stop = {"Behind": min(10, end), "Trail": 22, "Lead": 22}[view]
        meta = dict(
            up=cam.matrix[:, 2],
            focal=cam.focal,
            height=cam.eye[2],
            tee=s["tee"],
            k1=0.0,
            readout=p.scan,
            ball=pixel(sw.origin),
            target=pixel([1.7, 0, 0]),
            club=t.club,
            exposure=t.exposure,
            mode="portrait" if view == "Behind" else "horizontal",
            eye=cam.eye,
            matrix=cam.matrix,
            offset=offset,
            address=tap - offset,
            scan=p.scan,
            start=start,
            stop=stop,
            tap=tap,
        )
        cv2.setRNGSeed(t.seed)
        out, labels = [], []
        for k in range(start, stop):
            sec = (k + p.phase) / 240
            rgb, mask = frame(r, cam, sw, sec, t, p, origin)
            x, y, d = projected_ball(cam, sw, sec)
            d *= sw.radius / 0.021335
            area = float(cv2.sumElems(mask)[0] / 255)
            vis = min(1.0, area / (np.pi * (d / 2) ** 2))
            labels.append([k, x, y, d, vis])
            out.append(jpg(rgb, p))
        truth["views"][view] = labels
        save(folder / (view + ".json"), meta)
        np.savez(
            folder / (view + ".npz"),
            jpeg=np.concatenate(out),
            ends=np.cumsum([len(a) for a in out]),
        )
    save(folder / "truth.json", truth)
    return idx


SHORT = False


def initialize(root, short, split="dev"):
    global ROOT, CASES, SHORT, SPLIT
    SPLIT = split
    ROOT = root
    CASES = list(plans())
    SHORT = short


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument(
        "--short", action="store_true", help="Lead exposure control at 1/6000 second"
    )
    parser.add_argument("--workers", type=int, choices=[1, 2], default=1)
    parser.add_argument("--calibration-split", choices=("train", "test"))
    args = parser.parse_args()
    split = args.calibration_split or "dev"
    if split != "dev":
        if args.short or args.root.exists():
            parser.error("Use a fresh directory and standard exposures for calibration")
        code = """
        import {cameraEvent, uniqueEvents} from './course/engine/spin-pilot.js';
        import {writeFileSync} from 'node:fs';
        const check=uniqueEvents();
        for (let i=0;i<500;i++) {
          const event=cameraEvent(process.argv[1],i);
          check(event);
          writeFileSync(process.argv[2]+'/'+i+'.json',JSON.stringify(event),{flag:'wx'});
        }
        """
        events = args.root / "events"
        events.mkdir(parents=True)
        subprocess.run(
            ["node", "--input-type=module", "-e", code, split, str(events)], check=True
        )
    initialize(args.root, args.short, split)
    if not args.short:
        if (args.root / "roster.json").exists():
            raise FileExistsError("Use a fresh development run directory")
        roster()
    with ProcessPoolExecutor(
        max_workers=args.workers,
        initializer=initialize,
        initargs=(args.root, args.short, split),
    ) as pool:
        for i in pool.map(render, range(len(CASES))):
            print(i, flush=True)


if __name__ == "__main__":
    main()
