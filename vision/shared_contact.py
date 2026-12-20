"""Run the Swift dry contact law on complete club deliveries in one batch."""

import atexit
import subprocess
import tempfile
from functools import cache
from pathlib import Path

import numpy as np

_ROOT = Path(__file__).resolve().parents[1]
_BUILD = """
set -eu
flags=(-O -whole-module-optimization)
if [[ $(uname -s) == Linux ]]; then
  swiftc -O -parse-as-library -module-name simd -emit-object -emit-module \
    -emit-module-path "$1/simd.swiftmodule" iOS/Tools/portable/simd.swift -o "$1/simd.o"
  flags+=(-I "$1" "$1/simd.o")
fi
swiftc "${flags[@]}" iOS/Core/{Ball,Calibration,Launch,Spin,HorizontalDelivery}.swift \
  "${@:2}" -o "$1/contact"
"""


def build_tool(work, *, audit=False):
    sources = (
        ["iOS/Core/SharedImpact.swift", "iOS/Tools/SharedImpactAudit.swift"]
        if audit
        else ["iOS/Tools/SharedContact.swift"]
    )
    subprocess.run(
        ["bash", "-c", _BUILD, "build", work, *sources], cwd=_ROOT, check=True
    )
    return work / "contact"


@cache
def _binary():
    work = tempfile.TemporaryDirectory(prefix="shared-contact-")
    atexit.register(work.cleanup)
    return build_tool(Path(work.name))


def forward(clubs, delivery):
    """Predict [mph, elevation, direction, rpm, axis] from N complete deliveries.

    Pass an array of N app club names (e.g. "7 iron", "Driver") and an N×7
    matrix of speed (mph), path, attack, face, dynamic loft (degrees at face
    center), lateral and vertical contact (mm, positive toward toe and up).
    Unsupported or missing observations keep their position as all-NaN rows.
    """
    clubs = np.asarray(clubs, dtype=str)
    delivery = np.asarray(delivery, dtype=np.float64)
    if clubs.ndim != 1 or delivery.shape != (clubs.size, 7):
        raise ValueError("Expected one club name per row of an N×7 delivery matrix")
    if not clubs.size:
        return np.empty((0, 5))
    names, indices = np.unique(clubs, return_inverse=True)
    rows = np.column_stack((indices, delivery))
    result = subprocess.run(
        [_binary(), *names.tolist()],
        input=rows.tobytes(),
        stdout=subprocess.PIPE,
        check=True,
    )
    return np.frombuffer(result.stdout, dtype=np.float64).reshape(clubs.size, 5).copy()
