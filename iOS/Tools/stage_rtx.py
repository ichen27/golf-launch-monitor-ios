"""Deprecated. Regression fixtures only. Seal or stage one complete, explicitly requested Dimple camera pack."""

import argparse
import hashlib
import json
import os
import shutil
import struct
import tempfile
from pathlib import Path

if __package__:
    from .shared_schema import validate
else:
    from shared_schema import validate

MANIFEST = "manifest.json"
VIEWS = ("behind", "trail", "lead")
SHAPES = {
    "joint.bin": (b"pixels", b"\x01\x06\x60\x60"),
    "native/BallNet.bin": (b"patch", b"\x01\x03\x20\x20"),
    "native/PrecisionNet.bin": (b"pair", b"\x01\x06\x20\x20"),
    "native/DenseBall.bin": (b"pair", b"\x01\x06\x8e\x02\xe0\x03"),
    "native/PortraitDense.bin": (b"pixels", b"\x01\x02\x60\xe8\x01"),
    "native/PortraitSetup.bin": (b"pixels", b"\x01\x01\x20\x20"),
    "native/PortraitPrecision.bin": (b"pixels", b"\x01\x02\x20\x20"),
}
for position in VIEWS:
    for model, shape in (
        ("Setup", b"\x01\x01\x20\x20"),
        ("BallNet", b"\x01\x03\x20\x20"),
        ("DenseBall", b"\x01\x06\x60\x60"),
        ("PrecisionNet", b"\x01\x06\x20\x20"),
    ):
        SHAPES[f"ball/{position}/{model}.bin"] = (b"pixels", shape)

FILES = (
    set(SHAPES)
    | {"SharedImpact.json"}
    | {f"metrics/{view}.bin" for view in VIEWS}
    | {
        f"temporal/{view}-{kind}.bin"
        for view in VIEWS
        for kind in ("register", "single", "temporal")
    }
)


def inventory(folder, sealed):
    if folder.is_symlink() or not folder.is_dir():
        raise ValueError("Expected a camera pack directory")
    expected = FILES | ({MANIFEST} if sealed else set())
    directories = {p.as_posix() for f in expected for p in Path(f).parents}
    for path in folder.rglob("*"):
        key = path.relative_to(folder).as_posix()
        if path.is_symlink():
            raise ValueError(f"Linked camera asset {key}")
        if key in directories and path.is_dir():
            continue
        if key not in expected or not path.is_file():
            raise ValueError(f"Unexpected camera asset {key}")
    for key in expected:
        path = folder / key
        if not path.is_file() or not 0 < path.stat().st_size <= 32 * 1024**2:
            raise ValueError(f"Missing or invalid {key}")


def inspect_asset(key, data):
    """Check position and model type before signing the bundle's inventory."""
    if key == "SharedImpact.json":
        validate(json.loads(data))
        return
    if key in SHAPES:
        if not all(part in data[:128] for part in (*SHAPES[key], b"result")):
            raise ValueError(f"Wrong Core ML input in {key}")
        return
    view = Path(key).stem.split("-")[0]
    if key.startswith("metrics/"):
        if len(data) >= 12 and data[:8] == b"RTXMEAS1":
            size = int.from_bytes(data[8:12], "little")
            if (
                0 < size < len(data) - 12
                and json.loads(data[12 : 12 + size])["view"] == view
            ):
                return
    elif key.endswith("-register.bin"):
        if len(data) == 1008 and data.startswith(
            struct.pack("<4sI", b"RTR1", VIEWS.index(view))
        ):
            return
    else:
        width = 33 if key.endswith("-single.bin") else 429
        if len(data) > 16 and data.startswith(
            struct.pack("<4sIII", b"RTG1", VIEWS.index(view), width, 48)
        ):
            return
    raise ValueError(f"Wrong position or camera model in {key}")


def seal(folder):
    inventory(folder, False)
    hashes = {}
    for key in sorted(FILES):
        data = (folder / key).read_bytes()
        inspect_asset(key, data)
        hashes[key] = hashlib.sha256(data).hexdigest()
    with (folder / MANIFEST).open("x") as file:
        json.dump(dict(version=1, files=hashes), file, sort_keys=True)
        file.write("\n")


def stage(resources, source):
    target = resources / "RTX"
    if target.is_symlink():
        raise ValueError("Unexpected link in app resources")
    if not source:
        if target.exists():
            shutil.rmtree(target)
        return
    pack = Path(source)
    if pack.resolve() == target.resolve() or target.resolve() in pack.resolve().parents:
        raise ValueError("Keep the source camera pack outside staged resources")
    inventory(pack, True)
    manifest = (pack / MANIFEST).read_bytes()
    report = json.loads(manifest)
    if (
        not isinstance(report, dict)
        or set(report) != {"version", "files"}
        or type(report["version"]) is not int
        or report["version"] != 1
        or not isinstance(report["files"], dict)
        or set(report["files"]) != FILES
    ):
        raise ValueError("Expected complete v1 camera manifest")
    # Write exactly the bytes checked. Never copy unlisted files or an entire research directory.
    with tempfile.TemporaryDirectory(dir=resources) as tmp:
        result = Path(tmp) / "RTX"
        for key in sorted(FILES):
            data = (pack / key).read_bytes()
            if hashlib.sha256(data).hexdigest() != report["files"][key]:
                raise ValueError(f"Changed sealed camera file {key}")
            inspect_asset(key, data)
            (result / key).parent.mkdir(parents=True, exist_ok=True)
            (result / key).write_bytes(data)
        (result / MANIFEST).write_bytes(manifest)
        if target.exists():
            shutil.rmtree(target)
        result.rename(target)


if __name__ == "__main__":
    if not os.environ.get("DIMPLE_PARSER_FIXTURE_ROOT") or os.environ.get(
        "PLATFORM_NAME"
    ):
        raise SystemExit("Deprecated. See docs/ENVIRONMENTS.md for current models.")
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--seal", type=Path)
    mode.add_argument("--resources", type=Path)
    args = parser.parse_args()
    try:
        if args.seal:
            seal(args.seal)
        else:
            stage(args.resources, os.environ.get("DIMPLE_RTX_DIR"))
    except (OSError, ValueError, TypeError, KeyError) as exc:
        raise SystemExit(f"error: Dimple RTX pack: {exc}") from exc
