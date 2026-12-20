"""Camera-view order, pose ticks and shot authoring used by the RTX archive."""

import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
VIEWS = ("behind", "trail", "lead")
SIZE = 192
TICKS = (-5, -2, -1, 0, 1, 2, 3)
ROLES = {"train": 16, "dev": 2, "test": 4}
ENGINE = """
import {labels, bagEvent} from './course/bag_events.mjs';
import {readFileSync} from 'node:fs';
const data=JSON.parse(readFileSync(0,'utf8'));
console.log(JSON.stringify(data===null ? labels : data.map(bagEvent)));
"""


def engine(data):
    out = subprocess.run(
        ["node", "--input-type=module", "-e", ENGINE],
        cwd=ROOT,
        input=json.dumps(data),
        text=True,
        capture_output=True,
    )
    if out.returncode:
        raise ValueError(out.stderr[-600:])
    return json.loads(out.stdout)
