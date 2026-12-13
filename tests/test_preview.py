import json
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

import numpy as np

from flight import simulate
from preview import export


class PreviewTests(unittest.TestCase):
    @unittest.skipUnless(
        shutil.which("node"), "Optional JavaScript parity check requires Node.js"
    )
    def test_calibrated_preview(self):
        coefficients = [0.19, 0.31, 0.2, 1.5, 4]
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "model.json"
            html = Path(tmp) / "calibrated.html"
            src.write_text(
                json.dumps(
                    {"coefficients": coefficients, "shots": 30, "folds": [{}, {}, {}]}
                )
            )
            export(src, html)
            script = html.read_text().split("<script>")[1].split("</script>")[0]
        shots = [
            [30, 2, -20, 500, -45],
            [125, 15, 0, 3200, 8],
            [185, 11, 5, 2400, -15],
            [80, 48, 10, 10000, 20],
        ]
        script += (
            "\nconsole.log(JSON.stringify("
            + json.dumps(shots)
            + ".map(x=>{const f=flight(...x);return [f.carry,f.side,f.peak,f.hang]})))"
        )
        actual = json.loads(subprocess.check_output(["node", "-e", script], text=True))
        expected = simulate(shots, coefficients, 1 / 240)[:, :4]
        np.testing.assert_allclose(actual, expected, rtol=0, atol=0.001)
