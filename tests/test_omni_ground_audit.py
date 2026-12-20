"""Check the ground audit with a known roster and controlled contacts."""

import json
import unittest
from unittest.mock import patch

from vision import omni_ground_audit as ground


class GroundAuditTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.rows = list(map(json.loads, ground._ROSTER.read_text().splitlines()))
        cls.events = [{"id": row["event"]} for row in cls.rows if not row["control"]]

    def test_incomplete_or_changed_roster_never_runs(self):
        for altered in (self.rows[1:], list(reversed(self.rows))):
            with patch.object(ground, "assignments", return_value=altered):
                with self.assertRaisesRegex(ValueError, "252 published"):
                    ground.audit(self.events, None)

    def test_controls_profile_and_surface_counts(self):
        def effect(swing, row):
            self.assertEqual(swing, "measured" if row["club"] == "7i" else "base")
            fail = row["control"]
            return dict(
                kind="brush" if fail else "none",
                onset=-0.0025 if fail else None,
                overlap=0.00235 if fail else 0,
                clipped=fail,
                training_ok=not fail,
                exclusions=["contact_window_clipped"] if fail else [],
            )

        with (
            patch.object(ground, "assignments", return_value=self.rows),
            patch.object(ground, "setup", return_value=("base", None)),
            patch.object(ground, "equip") as fit,
            patch.object(
                ground, "wrap_swing", side_effect=lambda swing, name: name
            ) as wrap,
            patch.object(ground, "make_interaction", side_effect=effect),
        ):
            report = ground.audit(self.events, None)
        self.assertEqual(fit.call_count, 252)
        self.assertEqual(wrap.call_count, 16)
        self.assertEqual(report["summary"]["passed"], 216)
        self.assertEqual(report["summary"]["clipped"], 36)
        self.assertEqual(report["whiffs"]["rejected"], 36)
        self.assertEqual(report["exclusions"], {"contact_window_clipped": 36})
        self.assertEqual(report["by_split"]["dev"]["passed"], 36)
        self.assertEqual(report["by_ground"]["mat"]["total"], 140)
        self.assertEqual(report["by_response"]["brush"]["rejected"], 36)
        rows = report["rows"]
        self.assertEqual([r["row"] for r in rows], list(range(252)))
        self.assertIsNone(rows[0]["onset_ms"])
        miss = next(r for r in rows if r["control"])
        self.assertEqual(miss["onset_ms"], -2.5)
        self.assertEqual(miss["overlap_mm"], 2.35)
        self.assertFalse(miss["ground_ok"])
        self.assertNotIn(self.events[0]["id"], json.dumps(report, allow_nan=False))
        for row in rows:
            self.assertFalse(
                row.keys() & {"event", "family", "seed", "golfer", "camera", "path"}
            )
