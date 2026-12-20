"""Track individual swings locally, retaining original frame and crop coordinates."""

import argparse
import csv
import hashlib
import re
from concurrent.futures import ProcessPoolExecutor
from fractions import Fraction
from functools import lru_cache
from pathlib import Path

import numpy as np


def read_csv(path):
    with Path(path).open(encoding="utf-8-sig", newline="") as f:
        return list(csv.DictReader(f))


def records(source, kind, annotations=None):
    """IDs distinguish clips, not independent trials. Comparison crops are separate."""
    source = Path(source)
    folder = source / ("GolfDB-Swings-160px" if kind == "golfdb" else "Golf-Swings-HD")
    rows = read_csv(folder / "Index.csv")
    if kind == "comparison":
        lookup = {Path(x["file"]).name: x for x in rows if x["group"] == "Comparisons"}
        for i, r in enumerate(read_csv(annotations), 1):
            row = lookup[r["filename"]]
            yield item(folder, row, f"C{i:03}", r)
    elif kind == "hd":
        notes = {x["id"]: x for x in read_csv(annotations)}
        for i, r in enumerate(rows, 1):
            if r["group"] != "Comparisons":
                key = f"H{i:03}"
                yield item(folder, r, key, notes[key])
    elif kind == "golfdb":
        overrides = {x["id"]: x for x in read_csv(annotations)} if annotations else {}
        for r in rows:
            key = f"G{int(r['GolfDB_ID']):04}"
            yield item(
                folder,
                r,
                key,
                dict(
                    start=r["address"],
                    top=r["top"],
                    impact=r["impact"],
                    end=r["finish"],
                    **overrides.get(key, {}),
                ),
            )
    else:
        raise ValueError("Unknown collection")


def item(folder, r, key, labels):
    path = (folder / r["file"]).resolve()
    if not path.is_relative_to(folder.resolve()) or not re.fullmatch(
        r"[GHC][0-9]+", key
    ):
        raise ValueError("Invalid archive entry")
    width, height = int(r.get("width", 160)), int(r.get("height", 160))
    box = [
        int(labels.get(k, v))
        for k, v in zip(
            ("left", "top_px", "right", "bottom"), (0, 0, width, height), strict=True
        )
    ]
    a, t, i, b = [int(labels[k]) for k in ("start", "top", "impact", "end")]
    if not (
        0 <= a < b < int(r["frames"])
        and 0 <= box[0] < box[2] <= width
        and 0 <= box[1] < box[3] <= height
        and (t < 0 or i < 0 or t < i)
        and all(k == -1 or a <= k <= b for k in (t, i))
    ):
        raise ValueError(f"Invalid range for {key}")
    if labels.get("estimator") not in (None, "", "full", "heavy"):
        raise ValueError("Unsupported pose estimator")
    frame_map = [int(v) for v in (labels.get("frame_map") or "").split()]
    if frame_map and (
        sorted(set(frame_map)) != frame_map
        or frame_map[0] != a
        or frame_map[-1] != b
        or any(v >= 0 and v not in frame_map for v in (t, i))
    ):
        raise ValueError("Invalid playback sequence")
    return dict(
        id=key,
        path=str(path),
        fps=float(Fraction(r["fps"])),
        start=a,
        end=b,
        top=t,
        impact=i,
        crop=box,
        club=r.get("club", r.get("shot_or_club")),
        view=labels.get("view") or r.get("camera", r.get("view")),
        estimator=labels.get("estimator") or "full",
        speed=r["speed"],
        golfer=labels.get("golfer", r["golfer"]),
        source=r.get("source", r.get("source_url")),
        notes=labels.get("notes", ""),
        review=labels.get("review") or "",
        handedness=labels.get("handedness") or "unknown",
        frame_map=frame_map,
        replay_group=labels.get("replay_group", ""),
    )


def frames(row):
    if row.get("frame_map"):
        return sorted(set(row["frame_map"]))
    a, b = row["start"], row["end"]
    ids = set(np.rint(np.linspace(a, b, min(b - a + 1, 72))).astype(int))
    # Include every original frame in the immediate delivery window.
    for event in ("top", "impact"):
        n = row[event]
        if n >= 0:
            ids.update(range(max(a, n - 4), min(b, n + 4) + 1))
    return sorted(ids)


@lru_cache(maxsize=8)
def _digest(path, size, modified):
    """The source clip and task file may change even when IDs stay fixed."""
    with path.open("rb") as fp:
        return hashlib.file_digest(fp, "sha256").hexdigest()


def digest(path):
    path = Path(path)
    stat = path.stat()
    return _digest(path, stat.st_size, stat.st_mtime_ns)


def observe(job):
    import cv2
    import mediapipe as mp

    cv2.setNumThreads(1)
    row, dest, model, mode = job
    key = row["id"]
    file = dest / (key + ".npz")
    source_sha, model_sha = digest(row["path"]), digest(model)
    if file.exists():
        with np.load(file, allow_pickle=False) as cached:
            if (
                np.array_equal(cached["frame"], frames(row))
                and np.array_equal(cached["crop"], row["crop"])
                and cached["fps"] == row["fps"]
                and "estimator" in cached
                and cached["estimator"] == row["estimator"]
                and cached["mode"] == mode
                and "source_sha" in cached
                and cached["source_sha"] == source_sha
                and cached["model_sha"] == model_sha
            ):
                return key, -1
        raise ValueError(
            f"Observation settings changed for {key}. Use a fresh output directory."
        )
    v = mp.tasks.vision
    options = v.PoseLandmarkerOptions(
        base_options=mp.tasks.BaseOptions(model_asset_path=str(model)),
        running_mode=v.RunningMode.VIDEO if mode == "track" else v.RunningMode.IMAGE,
        min_pose_detection_confidence=0.30,
        min_pose_presence_confidence=0.30,
        min_tracking_confidence=0.4,
    )
    cap = cv2.VideoCapture(row["path"])
    ids = frames(row)
    start = ids[0]
    left, upper, right, bottom = row["crop"]
    if row["fps"] < 10:
        start = 0  # Variable rate comparison. OpenCV random seeking skips frames.
    elif start > 0:
        cap.set(cv2.CAP_PROP_POS_FRAMES, start)
    obs = np.full((len(ids), 33, 7), np.nan, dtype="f")
    try:
        with v.PoseLandmarker.create_from_options(options) as detector:
            for j, k in enumerate(ids):
                for _ in range(start, k):
                    if not cap.grab():
                        raise ValueError(f"Missing frame before {key} {k}")
                good, frame = cap.read()
                if not good:
                    raise ValueError(f"Missing frame {key} {k}")
                start = k + 1
                im = frame[upper:bottom, left:right]
                if min(im.shape[:2]) < 260:
                    im = cv2.resize(im, None, fx=2, fy=2, interpolation=cv2.INTER_CUBIC)
                im = mp.Image(
                    image_format=mp.ImageFormat.SRGB,
                    data=cv2.cvtColor(im, cv2.COLOR_BGR2RGB),
                )
                result = (
                    detector.detect_for_video(im, round(k * 1000 / row["fps"]))
                    if mode == "track"
                    else detector.detect(im)
                )
                if result.pose_world_landmarks:
                    obs[j] = [
                        [
                            w.x,
                            -w.y,
                            -w.z,
                            left + p.x * (right - left),
                            upper + p.y * (bottom - upper),
                            p.visibility,
                            p.presence,
                        ]
                        for w, p in zip(
                            result.pose_world_landmarks[0],
                            result.pose_landmarks[0],
                            strict=True,
                        )
                    ]
    finally:
        cap.release()
    np.savez_compressed(
        file,
        frame=ids,
        obs=obs,
        crop=row["crop"],
        fps=row["fps"],
        estimator=row["estimator"],
        mode=mode,
        source_sha=source_sha,
        model_sha=model_sha,
    )
    return key, round(float(np.isfinite(obs[:, 0, 0]).mean()), 3)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for k in ("source", "dest", "model"):
        p.add_argument(k, type=Path)
    p.add_argument("kind", choices=("golfdb", "hd", "comparison"))
    p.add_argument("--annotations", type=Path)
    p.add_argument("--heavy", type=Path)
    p.add_argument("--ids", nargs="+")
    p.add_argument("--mode", choices=("track", "image"), default="track")
    p.add_argument("--workers", type=int, choices=(1, 2), default=2)
    args = p.parse_args()
    if args.kind != "golfdb" and not args.annotations:
        p.error("HD and comparison crops require --annotations")
    rows = list(records(args.source, args.kind, args.annotations))
    if len({row["id"] for row in rows}) != len(rows):
        p.error("Duplicate clip IDs in index")
    args.dest.mkdir(exist_ok=True, parents=True)
    jobs = [
        (
            r,
            args.dest,
            args.heavy if r["estimator"] == "heavy" else args.model,
            args.mode,
        )
        for r in rows
        if not args.ids or r["id"] in args.ids
    ]
    if not jobs or (args.ids and {j[0]["id"] for j in jobs} != set(args.ids)):
        p.error("Unknown clip ID or empty selection")
    if any(j[2] is None for j in jobs):
        p.error("The selected annotations require --heavy")
    with ProcessPoolExecutor(args.workers) as pool:
        for key, coverage in pool.map(observe, jobs):
            print("coverage", key, coverage, flush=True)


if __name__ == "__main__":
    main()
