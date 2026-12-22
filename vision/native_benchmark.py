"""Run the frozen native detector and 3D solver against launch-benchmark-v1.

Read only the unlabelled input archives. Use the independent benchmark scorer
after freezing both reports. The supplied calibration is an input to this
system test. Impact, flight and the presence of a strike are unknown.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import io
import json
from contextlib import ExitStack
from hashlib import sha256
from pathlib import Path
from zipfile import ZipFile

import numpy as np

from .benchmark_run import INDEX, locked
from .flight_study import digest, geometry, write
from .native_detector import bridge
from .scene import Camera

MID = np.array([479.5, 269.5])
# A fixed search origin within the public 7–11 frame pre-roll. At 240 Hz
# Swift uses frame six as background, then estimates impact from the track.
# Never center the burst by its length. A short net shot can end early.
ANCHOR = 8


def archived_inputs(directory, lock):
    """Perform the same manifest, split and clip checks as benchmark_run.inputs
    while streaming compressed inputs on machines with limited free space.
    """
    split = lock["split"]
    manifest = locked(directory / (split + "-inputs.json"), lock["inputs_sha256"])
    if len(manifest) != lock["count"]:
        raise ValueError("Incorrect number of launch clips")
    seen = set()
    for path in sorted(directory.glob(split + "-*.zip")):
        with ZipFile(path) as archive:
            for entry in archive.infolist():
                uid = Path(entry.filename).stem
                if uid in seen or uid not in manifest or entry.filename != uid + ".npz":
                    raise ValueError("Unexpected or duplicate launch clip")
                seen.add(uid)
                clip = archive.read(entry)
                if sha256(clip).hexdigest() != manifest[uid]["sha256"]:
                    raise ValueError("Corrupt launch clip")
                yield uid, manifest[uid], io.BytesIO(clip)
    if seen != manifest.keys():
        raise ValueError("Incomplete launch split")


def camera_setup(uid, info):
    props = dict(info["camera"])
    props.update(eye=np.array(props["eye"]), aim=np.array(props["aim"]))
    cam = Camera(**props)
    if (cam.width, cam.height, info["fps"]) != (960, 540, 240):
        raise ValueError("Unexpected sensor or cadence")
    radius = info["diameter_mm"] / 2000
    world = np.array([0, 0, radius + info["tee_m"]])
    basis = cam.matrix
    rest = basis @ (world - cam.eye)
    if not (0.005 <= radius <= 0.05 and rest[2] > radius):
        raise ValueError("Invalid ball setup")
    scale = 1 + cam.k1 * np.sum((rest[:2] / rest[2]) ** 2)
    diameter = 2 * radius * cam.focal * scale / rest[2]
    raw = [*cam.project(world)[:2].tolist(), float(diameter)]
    mount = dict(
        id=uid,
        rest=rest.tolist(),
        height=float(cam.eye[2]),
        focal=cam.focal,
        up=basis[:, 2].tolist(),
        forward=basis[:, 0].tolist(),
    )
    return cam, raw, mount


def pinhole(cam, observations):
    """Undo Camera.project distortion after Swift accounts for raw row time."""
    result = []
    for time, x, y, diameter, confidence in observations:
        distorted = (np.array([x, y]) - MID) / cam.focal
        uv = distorted
        for _ in range(16):
            scale = 1 + cam.k1 * np.dot(uv, uv)
            if not 0.5 < scale < 1.5:
                break
            uv = distorted / scale
        else:
            check = uv * (1 + cam.k1 * np.dot(uv, uv))
            p = MID + cam.focal * uv
            if np.max(abs(check - distorted)) < 1e-7 and np.all(
                abs(p - MID) <= MID + 0.5
            ):
                result.append([time, *p.tolist(), float(diameter / scale), confidence])
    return result


def launch(fit):
    if fit["result"] != "resolved":
        return None
    forward, _, up = fit["velocity"]
    if forward <= 0 or up <= 0 or not 1 <= fit["mph"] <= 230:
        return None
    return [fit["mph"], fit["elevation"], fit["direction"]]


def compare(directory, split, detector, solver, models, output, *, temporal=None):
    from vision.scene_policy import deprecated

    deprecated("native benchmark on launch-v1 inputs")


def _compare_archived(
    directory, split, detector, solver, models, output, *, temporal=None
):
    import cv2

    from .trajectory_detect import read_frames

    cv2.setNumThreads(1)
    lock = json.loads((INDEX / f"{split}-lock.json").read_bytes())
    if lock["split"] != split:
        raise ValueError("Incorrect lock")
    output.mkdir(parents=True)

    def provenance():
        return dict(
            detector=digest(detector),
            solver=digest(solver),
            **({"temporal_detector": digest(temporal)} if temporal is not None else {}),
            adapter=digest(Path(__file__)),
            models={k: digest(v) for k, v in models.items()},
            anchor=ANCHOR,
            inputs_sha256=lock["inputs_sha256"],
        )

    run = provenance()
    write(output / "run.json", run)
    requests = {name: [] for name in models}
    with ExitStack() as stack:
        predictors = {
            k: stack.enter_context(
                bridge(
                    temporal if k == "selected" and temporal is not None else detector,
                    v,
                )
            )
            for k, v in models.items()
        }
        for index, (uid, info, stream) in enumerate(
            archived_inputs(directory, lock), 1
        ):
            camera, raw, mount = camera_setup(uid, info)
            images = np.stack(
                [
                    cv2.cvtColor(frame, cv2.COLOR_RGB2GRAY)
                    for frame in read_frames(stream)
                ]
            )
            if images.shape != (info["frames"], 540, 960):
                raise ValueError("Unexpected image dimensions")
            times = (np.arange(len(images)) - ANCHOR) / info["fps"]
            for key, predict in predictors.items():
                # The second output is a club track. The four v1 panels
                # only evaluate launch, including abstention on controls.
                output_rows = predict(images, times, raw, camera.readout)
                if temporal is not None and key == "selected":
                    rows, _ = output_rows
                else:
                    (rows,) = output_rows
                requests[key].append(dict(mount, observations=pinhole(camera, rows)))
            if index % 100 == 0:
                print(index, "clips", flush=True)
    outputs = {}
    for key, inputs in requests.items():
        fits = geometry(solver, inputs)
        outputs[key] = dict(
            inputs_sha256=lock["inputs_sha256"],
            weights=[run["models"][key]],
            model="Lead temporal transfer and AirborneTrack"
            if temporal is not None and key == "selected"
            else "Native regulation detector and AirborneTrack",
            predictions={fit["id"]: launch(fit) for fit in fits},
        )
    if provenance() != run:
        raise ValueError("Detector, solver or weights changed during inference")
    for name, result in outputs.items():
        write(output / (name + ".json"), result)
    write(
        output / "freeze.json",
        {name: digest(output / (name + ".json")) for name in outputs},
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("split", choices=("dev", "test"))
    for key in ("directory", "detector", "solver", "baseline", "selected", "output"):
        parser.add_argument(key, type=Path)
    parser.add_argument(
        "--temporal",
        type=Path,
        help="Run the selected temporal bridge off-position on all four panels",
    )
    args = parser.parse_args()
    compare(
        args.directory,
        args.split,
        args.detector,
        args.solver,
        {"baseline": args.baseline, "selected": args.selected},
        args.output,
        temporal=args.temporal,
    )
