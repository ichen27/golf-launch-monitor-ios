"""Generate candidate Lead layers and optional review renders, keeping labels separate."""

import argparse
import json
from collections import Counter
from pathlib import Path

import numpy as np

from vision.hybrid import data, experiment

from . import fit, scene, source


def _write(path, obj):
    with path.open("x") as out:
        json.dump(
            obj,
            out,
            allow_nan=False,
            default=lambda v: v.tolist(),
            separators=(",", ":"),
        )


def cases(rows, repeats, seed, practice):
    for spec in scene.plan(rows, repeats, seed):
        yield spec
        # Pair a pass through empty space with the same camera on one out of
        # three takes. The pair shares a motion group even across clubheads.
        if practice and (spec["seed"] - seed) % 3 == 0:
            yield dict(spec, hit=False, clip_id=spec["clip_id"] + "-practice")


def metadata(m):
    raw = m.row["delivery"]
    t = [f["club_row_s"] for f in m.frames]
    # Samples refer to the nominal face landmark, as distinct from measured
    # strike or contact-point velocity. Keep the rigid poses for later tasks.
    return dict(
        delivery=m.delivery,
        delivered_key=raw["impact_tick"] if m.spec["hit"] else None,
        club_local_to_usd=[m.transform(s).tolist() for s in t],
        club_landmark_velocities_mps=[
            ((m.club(s + 1e-5) - m.club(s - 1e-5)) / 2e-5).tolist() for s in t
        ],
        tool_origin_usd_m=m.origin.tolist(),
        landmark_local_m=m.point[:3].tolist(),
        face_normal_at_contact=(
            np.array(raw["face_normal_world"]) * scene.SIGN
        ).tolist()
        if m.spec["hit"]
        else None,
        contact_m=((np.array(raw["contact_world_m"]) - m.origin) * scene.SIGN).tolist()
        if m.spec["hit"]
        else None,
        separation_mph_deg_deg_rpm_deg=m.launch,
        synthetic_only=True,
    )


def generate(args):
    api = source.load(args.source)
    package = args.package.resolve()
    assets, sig, rows = api.sweep.checked(package, lead=True)
    by_id = {r["id"]: r for r in rows}
    bundle, digest = fit.restore(args.fit)
    out = args.output.resolve()
    out.mkdir(mode=0o700, parents=True, exist_ok=False)
    clips, skips = [], []
    table = list(cases(rows, args.repeats, args.seed, args.practice))
    counts = Counter()
    for spec in table:
        ident = spec["clip_id"]
        row = by_id[spec["motion_id"]]
        try:
            m = scene.Scene(api, package, row, spec, bundle, args.mode)
        except ValueError as e:
            if not args.record_rejections:
                raise
            skips.append(dict(id=ident, reason=str(e)))
            continue
        folder = out / "scenes" / ident
        folder.mkdir(parents=True)
        stage = folder / "scene.usda"
        m.write_layer(stage)
        path = folder / "trajectory.json"
        _write(path, m.path)
        record = dict(
            **spec,
            review_only=True,
            schema="dimple-lead-stage-v1",
            frames=m.frames,
            club=metadata(m),
            model_sha256=digest,
            plan_sha256=sig,
            stage_sha256=data.digest(stage),
            trajectory_sha256=data.digest(path),
            impact_mode=args.mode,
        )
        _write(folder / "scene.json", record)
        clips.append(
            dict(
                id=ident,
                motion=spec["motion_id"],
                split=spec["split"],
                diagnostic=spec["diagnostic"],
                sha256=data.digest(folder / "scene.json"),
            )
        )
        counts["diagnostic" if spec["diagnostic"] else spec["split"]] += 1
        print(ident, "written", flush=True)
    if not clips:
        raise ValueError("No valid captures")
    report = dict(
        schema="dimple-lead-collection-v1",
        review_only=True,
        reference=source.REVISION,
        package=assets,
        plan_sha256=sig,
        model_sha256=digest,
        choices=bundle["choices"],
        cases=clips,
        counts=counts,
        attempts=len(table),
        rejections=skips,
    )
    experiment.dump(out / "collection.json", report)
    print(dict(counts), len(skips), "rejected")


def reopen(folder, src, package, model):
    """Rebuild from trusted motion and fit, verifying all stage and label bytes."""
    api = source.load(src)
    _, sig, rows = api.sweep.checked(package, lead=True)
    bundle, digest = fit.restore(model)
    book = json.loads((folder / "collection.json").read_text())
    if (
        book["schema"] != "dimple-lead-collection-v1"
        or book["review_only"] is not True
        or book["reference"] != source.REVISION
        or sig != book["plan_sha256"]
        or digest != book["model_sha256"]
    ):
        raise ValueError("Capture sources changed")
    for item in book["cases"]:
        path = folder / "scenes" / item["id"]
        if path.parent != folder / "scenes" or item["sha256"] != data.digest(
            path / "scene.json"
        ):
            raise ValueError("Changed scene descriptor")
        spec = json.loads((path / "scene.json").read_text())
        if (
            data.digest(path / "scene.usda") != spec["stage_sha256"]
            or data.digest(path / "trajectory.json") != spec["trajectory_sha256"]
            or spec["clip_id"] != item["id"]
            or spec["review_only"] is not True
        ):
            raise ValueError("Unverified scene files")
        row = next(r for r in rows if r["id"] == item["motion"])
        if (
            spec["split"] != scene.SPLITS[int(row["id"].split("_")[-1])]
            or spec["diagnostic"] != (spec["venue"] == "Home")
            or spec["split"] != item["split"]
        ):
            raise ValueError("Changed split or venue")
        m = scene.Scene(api, package, row, spec, bundle, spec["impact_mode"])
        m.check_layer(path / "scene.usda")
        if (
            m.frames != spec["frames"]
            or m.launch != spec["club"]["separation_mph_deg_deg_rpm_deg"]
        ):
            raise ValueError("Recomputed launch or camera labels differ")
        yield m


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("source", type=Path, help="Pinned scene reader checkout")
    p.add_argument("package", type=Path, help="Checked NativeSweep package")
    p.add_argument("fit", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument(
        "--mode", choices=("response", "control", "speed"), default="response"
    )
    p.add_argument("--seed", type=int, default=2930)
    p.add_argument("--repeats", type=int, default=2)
    p.add_argument("--practice", action="store_true")
    p.add_argument("--record-rejections", action="store_true")
    args = p.parse_args()
    generate(args)


if __name__ == "__main__":
    main()
