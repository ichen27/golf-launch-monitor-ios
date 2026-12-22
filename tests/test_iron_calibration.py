"""Seven-iron private deployment contract and split isolation."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from iOS.Tools.shared_schema import fingerprint, validate_iron
from vision.iron_calibration import export

STAGE = Path(__file__).resolve().parents[1] / "tests/archived-stage-fixtures.sh"


class IronCalibrationTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        (self.root / "Fixtures").mkdir()
        self.rows = [
            dict(
                id=f"event-{i}",
                day="2026-01-01",
                delivery=dict(
                    club="7 Iron",
                    clubSpeed=75 if i % 2 else None,
                    dynamicLoft=22 if i % 3 else None,
                    attack=-4,
                    face=1,
                    path=-2,
                    side=3,
                    height=6,
                ),
                launch=dict(speed=100, loft=17, direction=1),
            )
            for i in range(12)
        ]
        self.manifest = [
            dict(
                event_id=f"event-{i}",
                family_id=f"event-{i}",
                split="train" if i < 12 else "dev",
                session_id="previous" if i < 12 else "new",
                day="2026-01-01" if i < 12 else "2026-01-02",
                modality="monitor",
                dataset="example",
                version="1",
            )
            for i in range(13)
        ]
        self.write()

    def write(self):
        (self.root / "train.json").write_text(json.dumps(self.rows[:6]))
        (self.root / "dev.json").write_text(json.dumps(self.rows[6:]))
        (self.root / "historical.jsonl").write_text(
            "".join(json.dumps(row) + "\n" for row in self.manifest)
        )

    def stage(self, source=None):
        result = subprocess.run(
            ["bash", str(STAGE)],
            env=dict(
                PATH=os.environ["PATH"],
                TARGET_BUILD_DIR=str(self.root),
                SRCROOT=str(self.root),
                UNLOCALIZED_RESOURCES_FOLDER_PATH="app",
                DIMPLE_IRON_CALIBRATION=str(source or ""),
            ),
            capture_output=True,
            text=True,
        )
        return result

    def test_only_export_seven_columns_and_preserve_missing_labels(self):
        model = export(self.root)
        self.assertEqual(set(model), {"modelID", "samples", "version"})
        self.assertEqual(model["samples"][0], [3, 6, -4, 3, 17, None, None])
        self.assertEqual(model["samples"][1], [3, 6, -4, 3, 17, 0.75, 5])
        self.rows[0]["launch"]["spin"] = 5000
        self.write()
        with self.assertRaisesRegex(ValueError, "launch only"):
            export(self.root)

    def test_reject_unknown_events_and_future_observations(self):
        self.rows[0]["id"] = "new"
        self.write()
        with self.assertRaisesRegex(ValueError, "inventory"):
            export(self.root)
        self.rows[0]["id"] = "event-0"
        self.manifest[-1]["day"] = "2025-12-31"
        self.write()
        with self.assertRaisesRegex(ValueError, "before the replay"):
            export(self.root)

    def test_version_shape_and_unexpected_fields(self):
        model = export(self.root)
        for change in (dict(version=2), dict(spin=6000), dict(modelID="wrong")):
            with self.assertRaises(ValueError):
                validate_iron(model | change)
        for v in (0, False, 2.0, "0.72"):
            invalid = dict(version=1, samples=[[3, 6, -4, 3, 17, v, 5]] * 12)
            with self.assertRaisesRegex(ValueError, "row"):
                validate_iron(invalid | dict(modelID=fingerprint(invalid)))

    def test_stage_integrity_and_incremental_cleanup(self):
        source = self.root / "IronCalibration.json"
        staged = self.root / "app/Experimental/IronCalibration.json"
        model = export(self.root)
        source.write_text(json.dumps(model))
        original = source.read_bytes()
        result = self.stage(source)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(staged.read_bytes(), original)
        model["samples"][0][0] = -5
        source.write_text(json.dumps(model))
        self.assertNotEqual(self.stage(source).returncode, 0)
        self.assertEqual(staged.read_bytes(), original)
        self.assertEqual(self.stage().returncode, 0)
        self.assertFalse(staged.exists())
