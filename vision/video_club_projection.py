"""Compare paired OpenUSD club trajectories on separate video marks."""

import argparse
import csv
import json
from pathlib import Path

import numpy as np

from vision.video_club_export import head_vertices
from vision.video_detail_course import TO_STAGE, lens


def project(points, view, perspective):
    """Project Y-up rig points into uncropped source image coordinates."""
    if not perspective:
        basis = np.array([view["right"], -np.asarray(view["up"])])
        return view["center"] + points @ basis.T * view["scale"]
    camera, focal = lens(view)
    eye = (points @ TO_STAGE - camera[3, :3]) @ camera[:3, :3].T
    if np.any(eye[..., 2] >= 0):
        raise ValueError("Point on or behind the camera plane")
    uv = eye[..., :2] / -eye[..., 2:] * [1, -1]
    return view["crop_center"] + uv * focal * view["side_px"] / 36


def errors(uv, mark):
    """Use the projected shaft line, grip origin and two head proxies."""
    grip, tip, groove = uv[:3]
    ray = tip - grip
    target = np.array([mark["dx"], mark["dy"]])
    if np.linalg.norm(ray) < 1e-6 or np.linalg.norm(target) < 1e-6:
        raise ValueError("Cannot measure a direction from a point")
    signed = np.degrees(
        np.arctan2(ray[0] * target[1] - ray[1] * target[0], ray @ target)
    )
    box_center = (uv[3:].min(0) + uv[3:].max(0)) / 2
    result = dict(
        shaft_deg=signed,
        absolute_deg=abs(signed),
        grip_px=np.linalg.norm(grip - [mark["hand_x"], mark["hand_y"]]),
        head_px=None,
        groove_px=None,
    )
    if "head_x" in mark:
        head = [mark["head_x"], mark["head_y"]]
        result.update(
            head_px=np.linalg.norm(box_center - head),
            groove_px=np.linalg.norm(groove - head),
        )
    return result


def paired_marks(checks, inputs):
    """Disallow repeated samples and reuse of fit keys in either version."""
    if not checks:
        raise ValueError("Missing observations")
    for clip, marks in checks.items():
        if not clip.isalnum():
            raise ValueError("Invalid clip id")
        keys = {m["key"] for m in marks}
        if not keys or len(keys) != len(marks):
            raise ValueError(f"Missing or repeated check marks for {clip}")
        for rays in inputs:
            if keys.intersection(m["key"] for m in rays[clip]):
                raise ValueError(f"Fit and check keys overlap for {clip}")


def measure(folder, clip, marks, weak, pinhole):
    from pxr import Usd, UsdGeom

    path = folder / "animated" / f"{clip}.usdc"
    stage = Usd.Stage.Open(str(path))
    xf = UsdGeom.Xform.Get(stage, "/Equipment")
    grooves = UsdGeom.Mesh.Get(stage, "/Equipment/Head/Grooves")
    face = np.asarray(grooves.GetPointsAttr().Get(), float).mean(0)
    local = np.vstack([[0, 0, 0], [0, 0, -1], face, head_vertices(path)])
    for mark in marks:
        key = mark["key"]
        if not stage.GetStartTimeCode() <= key <= stage.GetEndTimeCode():
            raise ValueError(f"Check outside animation for {clip} at {key}")
        mat = np.asarray(xf.ComputeLocalToWorldTransform(key))
        points = local @ mat[:3, :3] + mat[3, :3]
        for mode, view in (("weak", weak), ("pinhole", pinhole)):
            uv = project(points, view, mode == "pinhole")
            yield dict(
                id=clip,
                key=key,
                confidence=mark["confidence"],
                projection=mode,
                distance_m=view["distance_m"] if mode == "pinhole" else None,
                **errors(uv, mark),
            )


def summarize(records):
    yield "Development marks in source pixels | median / p90 / max, with sample count"
    yield "Shaft uses absolute angles. Grip uses the equipment origin. Head uses the"
    yield "projected mesh bounding box centre. Groove uses the mean groove vertex."
    yield "Weak uses a common camera. Pinhole includes the lens change."
    yield "Changes in these image residuals cannot establish 3D accuracy."
    for mode in ("weak", "pinhole"):
        for clip in [*sorted({r["id"] for r in records}), "all"]:
            yield f"\n{mode} {clip}"
            for column in ("absolute_deg", "grip_px", "head_px", "groove_px"):
                line = f"{column:>16}"
                for version in ("before", "after"):
                    values = [
                        r[column]
                        for r in records
                        if r["version"] == version
                        and r["projection"] == mode
                        and clip in (r["id"], "all")
                        and r[column] is not None
                    ]
                    stats = (
                        " / ".join(
                            f"{v:.2f}" for v in np.percentile(values, [50, 90, 100])
                        )
                        if values
                        else "n/a"
                    )
                    line += f"   {version} ({len(values):2d}) {stats}"
                yield line


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("before", "after", "views", "out"):
        parser.add_argument(name, type=Path)
    parser.add_argument(
        "--fit", type=Path, help="After directions if stored separately"
    )
    args = parser.parse_args()
    checks = json.loads((args.before / "checks/extra-directions.json").read_text())
    fit = args.fit or args.after / "inputs/directions.json"
    paired_marks(
        checks,
        [
            json.loads(p.read_text())
            for p in (args.before / "inputs/directions.json", fit)
        ],
    )
    weak = json.loads((args.before / "views.json").read_text())
    current = json.loads(args.views.read_text())
    records = []
    for clip, marks in checks.items():
        for version, folder, camera in (
            ("before", args.before, dict(weak[clip], distance_m=48.0)),
            ("after", args.after, current[clip]),
        ):
            for row in measure(folder, clip, marks, weak[clip], camera):
                records.append(dict(version=version, **row))
    args.out.mkdir(parents=True, exist_ok=True)
    with (args.out / "projection.csv").open("w", newline="") as file:
        writer = csv.DictWriter(file, fieldnames=list(records[0]))
        writer.writeheader()
        writer.writerows(records)
    summary = "\n".join(summarize(records)) + "\n"
    (args.out / "projection.txt").write_text(summary)
    print(summary, end="")


if __name__ == "__main__":
    main()
