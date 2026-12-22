import hashlib
import io
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision import flight_optics, flight_study
from vision import native_detector as native
from vision import native_detector_eval as replay
from vision import native_detector_pack as pack
from vision import native_detector_sweep as sweep

try:
    import cv2
except ImportError:
    cv2 = None


class NativeObservationTests(unittest.TestCase):
    def test_render_receipt_allows_only_last_bit_lighting_differences(self):
        self.assertTrue(
            sweep.same_parameter("level", 0.11871658613985811, 0.11871658613985808)
        )
        self.assertFalse(sweep.same_parameter("level", 0.118, 0.119))
        self.assertFalse(sweep.same_parameter("level", True, 1.0))
        self.assertFalse(sweep.same_parameter("level", float("nan"), 0.1))
        self.assertFalse(sweep.same_parameter("exposure_s", 0.00100000000000001, 0.001))

    def test_targets_solve_actual_readout_row_in_world_space(self):
        camera = dict(eye=[0, 0, 0], matrix=np.eye(3), focal=700)
        ticks = flight_optics.TICKS
        xyz = np.column_stack(
            (0.06 * ticks, 0.24 + 0.006 * ticks, np.full(len(ticks), 2.0))
        )
        p = pack.sensor_targets(camera, xyz, 0.002)
        offsets = 0.002 * 240 * ((p[:, 1] + 0.5) / 540 - 0.5)
        target = xyz + offsets[:, None] * [0.06, 0.006, 0]
        np.testing.assert_allclose(p, flight_optics.project(camera, target), atol=1e-6)
        self.assertGreater(abs(p[12, 0] - flight_optics.project(camera, xyz)[12, 0]), 1)
        with self.assertRaises(ValueError):
            pack.sensor_targets(camera, xyz, 0.1)

    def test_predeparture_rest_and_partial_exposures(self):
        camera = dict(
            eye=[0, 0, -2], matrix=np.eye(3), width=960, height=540, focal=700
        )
        trajectory = np.tile(flight_optics.REST, (27, 1))
        trajectory[3:, 0] = 0.11
        x, y, d = flight_optics.project(camera, trajectory[3])
        clip = dict(
            centers_m=trajectory,
            camera=camera,
            sha256="e" * 64,
            readout_s=0.0005,
            first_contact_tick=3.1,
        )
        frames = np.zeros((27, 80, 80), np.uint8)
        with patch.object(pack, "proposals", return_value=[[x, y, d, *([1] * 22)]]):
            rows = list(pack.training_rows(clip, frames, 0.001))
            self.assertEqual([r[0] for r in rows], [-1, 1, 2])
            self.assertEqual([r[-1] for r in rows], [0, 1, 1])
            clip.update(
                stationary=True,
                first_contact_tick=None,
                centers_m=np.tile(trajectory[0], (27, 1)),
            )
            rows = list(pack.training_rows(clip, frames, 0.001))
            self.assertEqual(len(rows), 25)
            self.assertTrue(all(r[-1] == 0 for r in rows))

    def test_repeated_paired_digests_allowed_only_if_identical(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder).resolve()
            a = "a" * 64 + "  Home-000000/rows.npz\n"
            b = "b" * 64 + "  Home-000000/complete.json\n"
            sums = root / "SHA256SUMS"
            sums.write_text(a + b + a)
            self.assertEqual(list(sweep.batches(root)), ["Home-000000"])
            for content in (
                a,
                a + b + a.replace("a" * 64, "c" * 64),
                a + b.replace("Home", "../Home"),
            ):
                sums.write_text(content)
                with self.assertRaises(ValueError):
                    sweep.batches(root)

    def test_transfer_rejects_positive_labels_from_stationary_and_wrong_manifest(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder).resolve()
            archive = root / "rows.npz"
            rows = np.zeros((2, 26), np.float32)
            rows[:, 0] = [-1, 1]
            rows[1, -1] = 1
            payload = io.BytesIO()
            np.savez(
                payload,
                schema=pack.SCHEMA,
                manifest="a" * 64,
                offsets=np.array([0, 2], np.int32),
                rows=rows,
            )
            archive.write_bytes(payload.getvalue())
            receipt = {
                "rows.npz": hashlib.sha256(payload.getvalue()).hexdigest(),
                "complete.json": "a" * 64,
            }
            clip = dict(
                stationary=False, exposure_s=0.001, readout_s=0, first_contact_tick=None
            )
            loaded = list(sweep.packed(root, "", receipt, [clip]))
            np.testing.assert_allclose(loaded[0][1], rows)
            with self.assertRaisesRegex(ValueError, "Untrustworthy"):
                list(sweep.packed(root, "", receipt, [dict(clip, stationary=True)]))
            receipt["complete.json"] = "c" * 64
            with self.assertRaisesRegex(ValueError, "Feature receipt"):
                list(sweep.packed(root, "", receipt, [clip]))

    def test_equal_burst_weights_keep_all_components_and_exclude_diagnostic_phase(self):
        short = np.ones((5, native.FEATURES + 4), dtype=np.float32)
        busy = np.repeat(short * 2, 200, axis=0)
        training, held, fractions = sweep.balanced(
            iter(
                [
                    ({"id": "s00_0"}, short),
                    ({"id": "s01_0"}, short[:0]),
                    ({"id": "s00_3"}, -short),
                    ({"id": "s00_1"}, busy),
                ]
            )
        )
        self.assertEqual(len(training), 1005)
        self.assertTrue(np.all(training > 0))
        np.testing.assert_array_equal(held, -short)
        weights = native.component_weights(30, len(training), fractions)
        self.assertAlmostEqual(weights[:30].sum(), 30)
        self.assertAlmostEqual(weights[30:35].sum(), 15)
        self.assertAlmostEqual(weights[35:].sum(), 15)
        with self.assertRaisesRegex(ValueError, "Missing training"):
            sweep.balanced([({"id": "s02_3"}, busy)])
        for bad in ([1], [0, 1], [-1, 1], [1, np.nan], [np.inf, 1]):
            with self.assertRaisesRegex(ValueError, "Invalid burst"):
                native.component_weights(30, 2, bad)

    def test_export_uses_the_same_weights_for_detection_and_center_refinement(self):
        # A constant feature vector forces one leaf, whose predictions can
        # be checked without depending on particular random split thresholds.
        x = np.ones(native.FEATURES)
        rows = [(x, None)] * 100 + [(x, (0, 0, 1))] * 50 + [(x, (1, 0, 1))] * 50
        weights = np.repeat([4.0, 1.0, 3.0], [100, 50, 50])
        result = native.fit(rows, weights)
        for tree in result["detector"]:
            self.assertEqual(tree["value"], [0.33333333])
        for tree in result["refinement"]:
            self.assertEqual(tree["value"], [0.75, 0.0, 1.0])

    def test_motion_phase_and_test_families_cannot_enter_fit(self):
        train = np.ones((70, 26), np.float32)
        withheld = -train
        a, b = sweep.sample([({"id": "s00_1"}, train), ({"id": "s00_3"}, withheld)])
        self.assertEqual(len(a), 36)
        self.assertTrue(np.all(a == 1))
        self.assertTrue(np.all(b == -1))
        self.assertFalse(
            set(sweep.SEALED).intersection(
                set(flight_study.DEVELOPMENT)
                | set(flight_study.DETECTOR)
                | set(flight_study.CORRECTION)
            )
        )

    def test_keep_missing_coverage_and_prefer_clean_controls(self):
        gap = replay.one(
            dict(id=1, view="trail", native={"result": "clockGap"}), {}, {1: [0, 0]}
        )
        result = replay.summary([gap])
        self.assertEqual(
            (result["clock_gap"], result["hits"], result["reviewed"]), (1, 0, 1)
        )
        small = dict(
            controls=dict(attempts=144, resolved=0),
            all=dict(attempts=576, hits=900, native=dict(within_all_limits=10)),
        )
        for view in flight_optics.VIEWS:
            small[view] = dict(native=dict(within_all_limits=2))
        false = dict(
            small,
            controls=dict(attempts=144, resolved=1),
            all=dict(attempts=576, hits=910, native=dict(within_all_limits=480)),
        )
        self.assertGreater(sweep.ranking(small), sweep.ranking(false))
        with self.assertRaises(ValueError):
            sweep.ranking(dict(small, controls=dict(attempts=1, resolved=0)))

    @unittest.skipUnless(
        cv2 is not None and os.environ.get("FLIGHT_DETECTOR"),
        "Requires native detector bridge and OpenCV",
    )
    def test_portable_rows_match_swift_feature_order_and_precision(self):
        seen = 0
        with native.bridge(Path(os.environ["FLIGHT_DETECTOR"])) as extract:
            for seed in flight_study.DETECTOR[:20]:
                pair = flight_optics.local_pair(seed, "trail", 5, "day")
                if pair is None:
                    continue
                base, frame, _ = pair
                (expected,) = extract(np.stack((base, frame)), [-0.008, 0.004])
                actual = pack.proposals(pack.blur(base), pack.blur(frame))
                np.testing.assert_allclose(actual, expected, atol=1e-7)
                seen += len(actual)
        self.assertGreater(seen, 40)

    def test_candidates_include_rejected_distractors_without_breaking_dimension(self):
        rng = np.random.default_rng(11)
        center = [47, 52, 15]
        positives = [[*center, *np.zeros(22)]]
        negatives = [[1, 2, 5, *np.zeros(22)] for _ in range(12)]
        data = native.examples(positives + negatives, center, rng)
        self.assertEqual(len(data), 9)
        self.assertEqual(data[0][1], [0, 0, 1])
        self.assertTrue(all(row[1] is None for row in data[1:]))
        with self.assertRaises(ValueError):
            native.examples([[1, 2, 3, 4]], center, rng)


if __name__ == "__main__":
    unittest.main()
