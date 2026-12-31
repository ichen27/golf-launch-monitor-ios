"""Load the approved camera/asset readers from the pinned, independent scene PR."""

import importlib
import importlib.util
import subprocess
import sys
from pathlib import Path

REVISION = "2bbea15b6fae226dffc55dca1636b33603eebcb5"


def load(checkout):
    """Use a separate Python namespace. No checkout switching or unpinned fallback."""
    root = Path(checkout).resolve()

    def git(*args):
        return subprocess.check_output(["git", "-C", root, *args], text=True).strip()

    if git("rev-parse", "HEAD") != REVISION or git(
        "status", "--porcelain", "--", "vision"
    ):
        raise ValueError("Use a clean scene source checkout at " + REVISION)
    name = "_dimple_coupled_camera"
    path = root / "vision/__init__.py"
    if name not in sys.modules:
        spec = importlib.util.spec_from_file_location(name, path)
        package = importlib.util.module_from_spec(spec)
        sys.modules[name] = package
        spec.loader.exec_module(package)
    elif Path(sys.modules[name].__file__) != path:
        raise ValueError("One camera checkout per interpreter")
    api = importlib.import_module(name + ".lead_rtx")
    if api.r.digest(api.FACE_TABLE) != api.FACE_HASH:
        raise ValueError("Unexpected club landmarks")
    return api
