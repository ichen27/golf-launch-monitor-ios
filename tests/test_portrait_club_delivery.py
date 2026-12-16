"""Regression checks for the offline delivery model. No private clips needed."""

import csv
import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

from vision.portrait_club_delivery import (
    DELIVERY,
    errors,
    features,
    field,
    labels,
    predict,
    score,
    tracks,
)


def recording():
    # Level lens. One pixel right projects to 2.5/500 metres at the ball.
    geometry = dict(
        matrix=[[0, 1, 0], [0, 0, 1], [1, 0, 0]],
        focal=500,
        eye=[-2.5, 0, 0.021335],
        teeMM=0,
        scan=0,
        address=[249.5, 149.5],
        offset=[20, 330],
    )
    centers = [dict(x=249.5 + d, y=149.5) for d in range(-10, 0, 2)]
    return dict(id="07-0", m=geometry, learned=dict(points=centers), legacy=None)


class TestClubDelivery(unittest.TestCase):
    def test_projection_scale_and_scan(self):
        row = recording()
        m, trace = row["m"], row["learned"]
        result = features(m, trace)
        self.assertEqual(len(result), 25)
        np.testing.assert_allclose(result[:5], [2.5, 1, 0, 0, 0])
        np.testing.assert_allclose(result[5:11], [0, 0, 0.01, 0, -0.03, 0], atol=1e-10)
        m["scan"] = 0.004
        self.assertAlmostEqual(
            features(m, trace)[7], 0.01 / (1 - 240 * 0.004 * 2 / 540)
        )

    def test_no_launch_reference_or_club_features(self):
        row = recording()
        expected = features(row["m"], row["learned"])
        row["m"].update(club="Driver", launch=[0], delivery=[400], centers=[])
        row["learned"].update(rmsPixels=99)
        np.testing.assert_array_equal(features(row["m"], row["learned"]), expected)
        for bad in (
            dict(scan=np.nan),
            dict(focal=0),
            dict(matrix=np.zeros((3, 3))),
            dict(offset=[999, 4]),
        ):
            with self.assertRaises(ValueError):
                features(row["m"] | bad, row["learned"])
        row["learned"]["points"].pop()
        with self.assertRaises(ValueError):
            features(row["m"], row["learned"])

    def test_duplicate_trace_family_overlap_and_frozen_model(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = root / "input.jsonl"
            source.write_text((json.dumps(recording()) + "\n") * 2)
            with self.assertRaisesRegex(ValueError, "Duplicate"):
                tracks(source)
            (root / "k.json").write_text(
                json.dumps(dict(family="seen", miss=True, delivery=None))
            )
            with self.assertRaisesRegex(ValueError, "overlap"):
                labels(root, ["k"], {"seen"})
            with self.assertRaisesRegex(ValueError, "Unmatched"):
                labels(root, ["unknown"], set())
            (root / "fit.json").write_text(json.dumps(dict(sha256="other")))
            (root / "ClubDelivery.json").write_text("{}")
            with self.assertRaisesRegex(ValueError, "Changed"):
                score(root, root)

    def test_nullable_fields_and_no_reads(self):
        result = errors([[1, None, 0, 0, 0, None, None]], model=[[3] * 7])
        self.assertEqual(result["labels"], [1, 0, 1, 1, 1, 0, 0])
        self.assertEqual(result["model"], [2, None, 3, 3, 3, None, None])
        self.assertEqual(errors([], model=[])["model"], [None] * 7)

    def test_phone_join_uses_legacy_only_when_learned_abstains(self):
        # A tiny three-layer export exposes only the signed view feature.
        net = dict(
            inputMean=[0] * 25,
            inputScale=[1] * 25,
            outputMean=[0] * 7,
            outputScale=[1] * 7,
            weights=[[[0], [1]] + [[0]] * 23, [[1]], [[1] * 7]],
            biases=[[0], [0], [0] * 7],
        )
        np.testing.assert_allclose(predict(net, np.full(25, -1)), np.zeros(7))
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            pred, refs, base, marks, controls = [
                root / x for x in ("traces", "shots", "base", "marks", "controls")
            ]
            row = recording()
            legacy = {**row, "id": "08-0", "legacy": row["learned"], "learned": None}
            control = {**row, "id": "06-0", "learned": None}
            # An unusable alternative must never enter a valid learned prediction.
            pred.write_text(
                "".join(
                    json.dumps(r) + "\n"
                    for r in [row | dict(legacy={}), legacy, control]
                )
            )
            refs.write_text(
                json.dumps(
                    dict(
                        shots=[
                            dict(clip=i, ref=dict.fromkeys(DELIVERY, 0))
                            for i in [7, 8, None]
                        ]
                    )
                )
            )
            base.write_text(
                "".join(
                    json.dumps(dict(id=k, values=[2] * 12)) + "\n"
                    for k in ["07-0", "08-0"]
                )
            )
            controls.write_text("06-0\n")
            with marks.open("w") as stream:
                writer = csv.writer(stream)
                writer.writerow(["id", "k", "x", "y", "extended_visible"])
                for key in ("07-0", "08-0"):
                    for i, p in enumerate(row["learned"]["points"]):
                        writer.writerow([key, i, p["x"], p["y"], 1])
            r = field(net, pred, refs, base, marks, controls)
            self.assertEqual(r["missingClip"], 1)
            self.assertEqual(r["controlTracks"], 0)
            self.assertEqual(r["paired"]["reads"], 1)
            self.assertEqual(r["combined"]["reads"], 2)
            self.assertEqual(r["paired"]["learned"], [1] * 7)
            self.assertEqual(r["paired"]["current"], [2] * 7)
            paired = field(net, pred, refs, base, marks, controls, alternate=pred)
            self.assertEqual(paired["shared"]["learned"], paired["shared"]["alternate"])
            self.assertEqual(paired["shared"]["reads"], 1)
            controls.write_text("07-0\n")
            with self.assertRaisesRegex(ValueError, "Unmatched"):
                field(net, pred, refs, base, marks, controls)
