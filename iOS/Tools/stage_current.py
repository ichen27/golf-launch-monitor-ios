"""Stage only verified camera models and the real-only regulation spin prior."""

import hashlib
import json
import math
import os
import shutil
import sys
from pathlib import Path

# Use the checkout this build belongs to, even under Xcode's system Python.
sys.path.insert(0, str(Path(__file__).resolve().parents[2]))


DEPRECATED = (
    "DIMPLE_HORIZONTAL_DIR",
    "CLUB_MODEL_DIR",
    "PORTRAIT_MODEL_DIR",
    "DIMPLE_RTX_DIR",
    "DIMPLE_STUDY_DIR",
    "DIMPLE_SHARED_IMPACT",
    "DIMPLE_IRON_CALIBRATION",
    "TRAIL_FIT",
    "STRIKE_FIT",
    "STRIKE_NETWORK_DIR",
)
MODELS = (
    ("DIMPLE_FLIGHT_DETECTOR", "FlightDetector.json", "flight-detector-receipt.json"),
    ("DIMPLE_LEAD_TEMPORAL", "LeadTemporal.json", "fit.json"),
    ("DIMPLE_SPIN_MODEL", "Fixtures/SpinModels.json", None),
)


def check_lead(data):
    for layer, width, count in (
        ("temporal", 45, 12),
        ("first", 64, 48),
        ("second", 48, 32),
        ("output", 32, 8),
    ):
        for key, size in (("weights", width * count), ("bias", count)):
            values = data[layer][key]
            if len(values) != size or not all(
                math.isfinite(x) and abs(x) <= 100 for x in values
            ):
                raise ValueError(f"Invalid Lead {layer} {key}")
    if (
        not all(len(data[k]) == 103 for k in ("mean", "scale"))
        or not all(abs(x) < 1e5 for x in data["mean"])
        or not all(0 < x < 1e6 for x in data["scale"])
        or not all(0.05 <= data[k] <= 0.99 for k in ("ballThreshold", "clubThreshold"))
    ):
        raise ValueError("Invalid Lead normalization or threshold")


def checked_bytes(path, receipt_name):
    # The camera test host exports only iOS and its fixtures. No private
    # model may be requested without the full checkout and its validators.
    raw = path.read_bytes()
    data = json.loads(raw)
    if receipt_name is None:
        from vision.spin_source import verify_spin

        if verify_spin(path) != data:
            raise ValueError("Spin prior changed during staging")
        return raw, None

    from vision import model_source

    lead = receipt_name == "fit.json"
    schema = model_source.LEAD if lead else model_source.NATIVE
    receipt = model_source.verify_model(path, schema)
    key = "model" if lead else "detector"
    if hashlib.sha256(raw).hexdigest() != receipt[key]:
        raise ValueError("Camera model changed during staging")
    if lead:
        check_lead(data)
    elif not all(data.get(k) for k in ("detector", "refinement")):
        raise ValueError("Expected a native 3D detector")
    # Do not ship private inventory, training diagnostics or run paths.
    stamp = {k: receipt[k] for k in (key, "training_source", "scene", "plans")}
    return raw, json.dumps(stamp, sort_keys=True).encode()


def stage(root, resources, env):
    fixtures = root / "Fixtures"
    target = resources / "Fixtures"
    if target.is_symlink() or target.resolve() == fixtures.resolve():
        raise ValueError("Expected separate app resources and source fixtures")
    target.mkdir(parents=True, exist_ok=True)
    # Xcode can leave outputs behind across incremental builds and branch changes.
    for pack in ("Experimental", "Portrait", "RTX"):
        path = resources / pack
        if path.is_symlink():
            path.unlink()
        elif path.exists():
            shutil.rmtree(path)
    for _, name, receipt in MODELS:
        (resources / name).unlink(missing_ok=True)
        if receipt:
            (resources / receipt).unlink(missing_ok=True)
    for name in (
        "BallNet.bin",
        "DenseBall.bin",
        "PrecisionNet.bin",
        "FoamModel.json",
        "FoamExtended.json",
        "FlightProfile.json",
    ):
        (target / name).unlink(missing_ok=True)
    for key in DEPRECATED + ("SWINGSCOPE_EXPERIMENTS", "DIMPLE_STUDY"):
        value = env.get(key)
        if value and (key in DEPRECATED or value.upper() not in ("NO", "FALSE", "0")):
            raise ValueError(
                f"Deprecated model setting {key}. See docs/ENVIRONMENTS.md"
            )
    for path in fixtures.rglob("*"):
        if path.is_symlink():
            raise ValueError(f"Unexpected fixture link {path}")
        if path.is_dir() or path.name in (
            "Replay.json",
            "Replay.mov",
            "Preview.jpg",
            ".DS_Store",
        ):
            continue
        if path.parent != fixtures or path.name not in (
            "FlightProfile.json",
            "PhysicsLab.html",
            "NativePhysics.js",
        ):
            raise ValueError(
                f"Deprecated or unexpected fixture {path}. Keep weights outside Fixtures."
            )
    profile = fixtures / "FlightProfile.json"
    if profile.is_file():
        raw = profile.read_bytes()
        values = json.loads(raw)
        if (
            not isinstance(values, list)
            or len(values) != 5
            or not all(type(x) in (int, float) and math.isfinite(x) for x in values)
        ):
            raise ValueError("Expected five flight coefficients")
        (target / profile.name).write_bytes(raw)
    # Check the entire set before exposing any weights to an incremental build.
    exports = {}
    for key, name, receipt in MODELS:
        if env.get(key):
            raw, stamp = checked_bytes(Path(env[key]), receipt)
            exports[resources / name] = raw
            if receipt:
                exports[resources / receipt] = stamp
    for path, raw in exports.items():
        path.write_bytes(raw)


if __name__ == "__main__":
    try:
        stage(Path(sys.argv[1]), Path(sys.argv[2]), os.environ)
    except (KeyError, OSError, ValueError, TypeError, OverflowError) as exc:
        raise SystemExit(f"error: Dimple model staging failed: {exc}") from exc
