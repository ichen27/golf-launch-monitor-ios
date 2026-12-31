"""Deprecated. Regression fixtures only. Stage only the exports consumed by the horizontal capture pipelines."""

import json
import math
import os
import shutil
import sys
from pathlib import Path

# Fixed input shapes in the Core ML protobufs written by the repository's
# exporters. Checking the header catches swapped files, pointers and checkpoints
# without installing coremltools on the build host. Core ML still compiles on iOS.
CORE_ML = {
    "BallNet.bin": (b"patch", b"result", b"\x01\x03\x20\x20"),
    "DenseBall.bin": (b"pair", b"result", b"\x01\x06\x8e\x02\xe0\x03"),  # 1x6x270x480
    "PrecisionNet.bin": (b"pair", b"result", b"\x01\x06\x20\x20"),
    "Delivery.bin": (b"track", b"delivery", b"\x01\x0c\x09"),
}
# StrikeNetwork exports are flat JSON, separate from the Core ML detectors.
# Each entry gives allowed input sizes, image side and allowed output sizes.
STRIKE = {
    "ball": ((784,), 28, (4,)),
    "club": ((3072,), 32, (7,)),
    "optical": ((13,), 0, (1,)),
    "launch": ((8,), 0, (1,)),
    "spin": ((19,), 0, (2,)),
    "approach": ((20, 28), 0, (2, 6)),
}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def vector(values, n):
    return (
        isinstance(values, list)
        and len(values) == n
        and all(type(x) in (int, float) and math.isfinite(x) for x in values)
    )


def check_spin(model):
    require(
        vector(model["lower"], 3)
        and vector(model["upper"], 3)
        and all(model["lower"][i] <= model["upper"][i] for i in range(3)),
        "invalid launch bounds",
    )
    ranker = model["optical"]
    n = 14  # Rotation.peak uses eight summary features and six lag bands.
    require(
        vector(ranker["mean"], n)
        and vector(ranker["scale"], n)
        and min(ranker["scale"]) > 0
        and len(ranker["layers"]) == 3,
        "invalid optical ranker",
    )
    for layer in ranker["layers"]:
        rows = layer["weights"]
        require(
            rows
            and vector(layer["bias"], len(rows))
            and all(vector(row, n) for row in rows),
            "invalid ranker weights",
        )
        n = len(rows)
    require(
        n == 1 and len(model["trees"]) == 120, "expected one score and 120 prior trees"
    )
    for tree in model["trees"]:
        require(tree, "empty tree")
        for i, node in enumerate(tree):
            feature = node["feature"]
            require(
                vector([node["threshold"], node["back"], node["side"]], 3)
                and all(type(node[k]) is int for k in ("feature", "left", "right"))
                and (
                    feature == -2
                    or (
                        0 <= feature < 3
                        and i < node["left"] < len(tree)
                        and i < node["right"] < len(tree)
                    )
                ),
                "invalid prior tree node",
            )


def check_trail(model):
    for key in ("driver", "iron"):
        family = model[key]
        require(
            type(family["speedScale"]) in (int, float)
            and 0.94 <= family["speedScale"] <= 1.06
            and len(family["use"]) == 8
            and all(type(x) is bool for x in family["use"]),
            f"invalid {key} calibration",
        )
        for name in ("motion", "simple"):
            r = family[name]
            columns = r["columns"]
            n = len(columns)
            require(
                1 <= n <= 34
                and len(set(columns)) == n
                and all(type(c) is int and 0 <= c < 34 for c in columns)
                and type(r["vector"]) is bool
                and vector(r["center"], n)
                and vector(r["scale"], n)
                and min(r["scale"]) > 0
                and vector(r["bias"], 8)
                and len(r["weights"]) == 8
                and all(vector(row, n) for row in r["weights"]),
                f"invalid {key} {name} regression",
            )


def check_strike(model):
    require(
        vector(model["scaleWeights"], 6) and model["branches"],
        "invalid strike calibration",
    )
    require(
        all(vector(v, 15) for v in model["clubWeights"].values()),
        "invalid club weights",
    )
    for branch in model["branches"]:
        n = branch["count"]
        require(
            n in (9, 14, 17, 19)
            and vector(branch["rpm"], n)
            and vector(branch["axis"], n),
            "invalid strike branch",
        )


def check_network(name, model):
    inputs, side, outputs = STRIKE[name]
    require(
        all(type(model[k]) is int for k in ("inputs", "side", "outputs"))
        and model["inputs"] in inputs
        and model["side"] == side
        and model["outputs"] in outputs
        and 1 <= len(model["layers"]) <= 32,
        "incompatible network shape",
    )
    if name == "spin":
        require(model["encoding"] in ("direct", "vector"), "invalid spin encoding")
    if name == "approach":
        require(
            model["encoding"] in ("standard", "extended"), "invalid approach policy"
        )
    size = model["inputs"]
    for layer in model["layers"]:
        op = layer["op"]
        if op in ("relu", "tanh", "sigmoid"):
            continue
        if op in ("max", "avg"):
            require(side >= 2, "invalid pool")
            size = size // (side * side) * (side // 2) ** 2
            side //= 2
            continue
        if op == "conv":
            k, pad, step = layer["kernel"], layer["pad"], layer["stride"]
            require(
                side
                and all(type(x) is int for x in (k, pad, step))
                and k in (1, 3, 5)
                and step in (1, 2)
                and pad in (0, k // 2)
                and side + 2 * pad >= k,
                "invalid convolution",
            )
            size = size // (side * side) * k * k
            side = (side + 2 * pad - k) // step + 1
            require(size * side * side <= 4_194_304, "oversized convolution")
        else:
            require(op == "dense", "unknown operator")
            side = 0
        count = len(layer["bias"])
        require(
            count
            and vector(layer["bias"], count)
            and vector(layer["weights"], size * count),
            "invalid layer weights",
        )
        size = count * max(1, side * side)
        require(size <= 1_048_576, "oversized layer")
    require(size == model["outputs"], "invalid output size")


def validate(source, name):
    require(source.is_file() and source.stat().st_size, f"missing or empty {name}")
    if name in CORE_ML:
        with source.open("rb") as stream:
            header = stream.read(8192)
        require(
            header.startswith(b"\x08")
            and all(field in header for field in CORE_ML[name]),
            "expected the exported Core ML input and output signature",
        )
        return
    if name == "IronCalibration.json":
        from shared_schema import validate_iron

        require(source.stat().st_size <= 512_000, "oversized seven-iron calibration")
        validate_iron(json.loads(source.read_bytes()))
        return
    if name == "SharedImpact.json":
        from shared_schema import validate as validate_shared

        require(source.stat().st_size <= 1_000_000, "oversized shared impact export")
        validate_shared(json.loads(source.read_bytes()))
        return
    if name == "TrailFit.json":
        require(source.stat().st_size <= 512_000, "oversized calibration")
    if Path(name).stem in STRIKE:
        require(source.stat().st_size < 32_000_000, "oversized network")
    model = json.loads(source.read_bytes())
    version = 2 if name == "TrailFit.json" else 1
    require(
        type(model["version"]) is int and model["version"] == version,
        f"expected version {version}",
    )
    if name == "SpinModels.json":
        check_spin(model)
    elif name == "TrailFit.json":
        check_trail(model)
    elif name == "StrikeFit.json":
        check_strike(model)
    else:
        check_network(Path(name).stem, model)


def stage(root, resources, env):
    fixtures = root / "Fixtures"
    target = resources / "Experimental"
    pack = env.get("DIMPLE_HORIZONTAL_DIR")
    club = env.get("CLUB_MODEL_DIR")
    legacy = env.get("SWINGSCOPE_EXPERIMENTS")
    require(
        legacy in (None, "", "YES", "NO"), "SWINGSCOPE_EXPERIMENTS must be YES or NO"
    )
    ball_dir = Path(pack) if pack else fixtures
    shared = env.get("DIMPLE_SHARED_IMPACT")
    iron = env.get("DIMPLE_IRON_CALIBRATION")
    exports = {
        target / "SharedImpact.json": Path(shared) if shared else None,
        target / "IronCalibration.json": Path(iron) if iron else None,
    }

    # Analysis only runs the trajectory pair with the BallNet fallback available.
    detectors = ("BallNet.bin", "DenseBall.bin", "PrecisionNet.bin")
    pair = any((ball_dir / name).exists() for name in detectors[1:])
    for name in (*detectors, "SpinModels.json"):
        source = ball_dir / name
        required = pack or source.exists() or (pair and name in detectors)
        exports[resources / "Fixtures" / name] = source if required else None

    if pack:
        delivery = Path(club or pack) / "Delivery.bin"
    elif legacy == "YES" or (club and legacy != "NO"):
        delivery = Path(club or root.parent / "private/club-lab") / "Delivery.bin"
    else:
        delivery = None
        if club:
            print(
                "warning: SWINGSCOPE_EXPERIMENTS=NO disables standalone CLUB_MODEL_DIR."
            )
    exports[target / "Delivery.bin"] = delivery
    for name, flag in (("TrailFit", "TRAIL_FIT"), ("StrikeFit", "STRIKE_FIT")):
        exports[target / f"{name}.json"] = Path(env[flag]) if env.get(flag) else None

    networks = env.get("STRIKE_NETWORK_DIR")
    if networks:
        require(env.get("STRIKE_FIT"), "STRIKE_NETWORK_DIR requires STRIKE_FIT")
    approach = networks and (Path(networks) / "approach.json").exists()
    for name in STRIKE:
        source = Path(networks) / f"{name}.json" if networks else None
        required = source and (
            name in ("ball", "club", "optical") or source.exists() or approach
        )
        exports[target / "Strike" / f"{name}.json"] = source if required else None

    for dest, source in exports.items():
        if source:
            try:
                validate(source, dest.name)
            except (
                ValueError,
                KeyError,
                TypeError,
                AttributeError,
                OSError,
                OverflowError,
            ) as error:
                raise ValueError(f"{dest.name} ({source}): {error}") from error
    # Sync only known exports. Folder references can leave obsolete weights in
    # incremental builds even when the caller has removed the build settings.
    for dest, source in exports.items():
        if dest.is_symlink():
            dest.unlink()
        if source:
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, dest)
        else:
            dest.unlink(missing_ok=True)
    print(
        "Dimple horizontal exports:",
        ", ".join(p.name for p, src in exports.items() if src)
        or "none (no private weights)",
    )


if __name__ == "__main__":
    if not os.environ.get("DIMPLE_PARSER_FIXTURE_ROOT") or os.environ.get(
        "PLATFORM_NAME"
    ):
        raise SystemExit("Deprecated. See docs/ENVIRONMENTS.md for current models.")
    try:
        stage(Path(sys.argv[1]), Path(sys.argv[2]), os.environ)
    except (ValueError, OSError) as error:
        sys.exit(f"error: {error}")
