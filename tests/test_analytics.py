"""Recompute headline results from archived synthetic trials without private weights."""

import re
import unittest
import xml.etree.ElementTree as ET
from collections import defaultdict
from pathlib import Path

from analytics_export import fallback
from charts import OUT, figures, load
from vision.motion_score import score

TRIALS = "analytics/trials/"


class AnalyticsTests(unittest.TestCase):
    def test_charts_match_archived_results(self):
        for name, svg in figures().items():
            ET.fromstring(svg)
            self.assertEqual((OUT / name).read_text(), svg, name)

    def test_camera_counts_include_missed_strikes(self):
        for split, poses, swings in [("grid", 36, 60), ("confirm", 7, 140)]:
            rows = load(f"{TRIALS}placement-{split}.json")
            groups = defaultdict(list)
            for row in rows:
                groups[row["cm"], row["angle"]].append(row)
            summary = load(f"placement/{split}.summary.json")
            self.assertEqual(len(groups), poses)
            self.assertEqual(set(groups), {(s["cm"], s["angle"]) for s in summary})
            self.assertEqual(len({r["seed"] for r in rows}), swings)
            for s in summary:
                group = groups[s["cm"], s["angle"]]
                self.assertEqual(len(group), swings)
                self.assertEqual(len({r["seed"] for r in group}), swings)
                for label, indoor in [
                    ("all", None),
                    ("indoor", True),
                    ("outdoor", False),
                ]:
                    trials = [
                        r for r in group if indoor is None or r["inside"] == indoor
                    ]
                    hits = [r for r in trials if not r["miss"]]
                    reads = [r for r in hits if r["estimate"] is not None]
                    good = sum(
                        all(
                            abs(r["actual"][i] - r["estimate"][i]) <= limit
                            for i, limit in enumerate([3, 1.5, 1.5])
                        )
                        for r in reads
                    )
                    self.assertEqual(
                        [
                            s[label][k]
                            for k in [
                                "swings",
                                "hits",
                                "read",
                                "within_all",
                                "false_triggers",
                            ]
                        ],
                        [
                            len(trials),
                            len(hits),
                            len(reads),
                            good,
                            sum(
                                r["miss"] and r["estimate"] is not None for r in trials
                            ),
                        ],
                    )

    def test_motion_predictions_match_scorecards(self):
        for split, report in [("confirm", "results"), ("stress", "varied")]:
            labels = load(f"{TRIALS}motion-{split}-labels.json")
            pred = load(f"{TRIALS}motion-{split}-predictions.json")
            self.assertEqual(score(labels, pred), load(f"motion/{report}.json"))
        with self.assertRaises(ValueError):
            fallback(None, labels, {})

    def test_marker_scores(self):
        for d in load("motion/markers.json").values():
            errors = d["errors_rpm_deg"]
            self.assertEqual(len(errors), d["attempts"])
            good = [e for e in errors if e is not None]
            self.assertEqual(len(good), d["reads"])
            self.assertEqual(sum(r <= 300 and a <= 5 for r, a in good), d["passed"])

    def test_foam_counts_and_error_columns(self):
        data = load("motion/foam.json")
        self.assertEqual(data["error_order"][5], "carry_yd")
        for d in data["tests"].values():
            self.assertLessEqual(d["carry_within_10yd"], d["returned"])
            self.assertLessEqual(d["returned"], d["attempts"])
            self.assertEqual(len(d["mae"]), len(data["error_order"]))

    def test_no_empirical_rows_in_synthetic_audits(self):
        for rows in [
            load(TRIALS + "launch.json"),
            load(TRIALS + "rear-tracking.json")["clips"],
        ]:
            self.assertTrue(rows)
            self.assertTrue(all(r["empirical"] is False for r in rows))

    def test_local_document_links(self):
        root = Path(__file__).resolve().parents[1]
        for file in [
            root / "README.md",
            root / "iOS/README.md",
            *(root / "docs").glob("*.md"),
        ]:
            for link in re.findall(r"\]\(([^)]+)\)", file.read_text()):
                if not link.startswith(("https:", "http:", "#")):
                    self.assertTrue(
                        (file.parent / link.split("#")[0]).exists(),
                        f"{file.name} links to {link}",
                    )
