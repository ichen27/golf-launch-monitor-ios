"""Synthetic checks for the single-angle, development-only comparison."""

import unittest

import numpy as np

from vision.range_reference import SHAPE, TIMES, compare, match_times, measure


class RangeReferenceTests(unittest.TestCase):
    def test_nearest_phone_tick_preserves_annotated_residual(self):
        pts = np.arange(81) / 240
        ids, relative = match_times(pts, 40 / 240 + 0.00018)
        np.testing.assert_array_equal(ids, np.arange(28, 53))
        np.testing.assert_allclose(relative, TIMES - 0.00018)
        for bad in (np.delete(pts, 39), pts[::-1], np.full_like(pts, np.nan)):
            with self.assertRaises(ValueError):
                match_times(bad, 40 / 240)

    def test_setup_and_flight_are_independent_of_background_or_missing_pixels(self):
        frame = np.zeros(SHAPE[1:], np.uint8)
        frame[413:423, 531:541] = [245, 105, 20]
        # Color patch in the excluded third is never part of the scene estimate.
        frame[:, 640:] = 255
        pixels = np.broadcast_to(frame, SHAPE).copy()
        pixels[12, 418:423, 531:541] = 0
        for i in range(4):
            y = 392 - 25 * i
            pixels[13 + i, y : y + 10, 531:541] = [195, 40, 0]
        # Two plausible orange objects make a measurement ambiguous.
        pixels[13, 387:397, 571:581] = [180, 0, 0]
        # Below the red-chroma threshold.
        pixels[14, 367:377, 531:541] = [120, 71, 0]
        info = measure(pixels)
        stats = info["metrics"]
        self.assertEqual(stats["setup_count"], 12)
        self.assertEqual(stats["setup_x_px"], 535.5)
        self.assertAlmostEqual(stats["diameter_px"], 20 / np.sqrt(np.pi))
        self.assertEqual(stats["impact_area_ratio"], 0.5)
        self.assertEqual(stats["flight_count"], 2)
        self.assertAlmostEqual(stats["flight_aspect"], 1)
        self.assertIsNone(info["orange_samples"][13])
        self.assertIsNone(info["orange_samples"][14])
        self.assertEqual(stats["rise_at_16ms_px"], 96)
        self.assertEqual(stats["luma_p50"], 0)
        self.assertIsNone(stats["edge_width_px"])

    def test_temporal_estimate_uses_quiet_tiles_only(self):
        frames = np.full(SHAPE, 118, np.uint8)
        frames[1::2] += 2
        frames[:, :60] = 10
        frames[:, :, 640:] = 245
        metrics = measure(frames)["metrics"]
        self.assertGreater(metrics["flat_tile_count"], 32)
        self.assertAlmostEqual(metrics["temporal_variation"], np.sqrt(2), places=4)
        self.assertIsNone(metrics["impact_area_ratio"])

    def test_report_subtracts_source_and_preserves_no_reads(self):
        frame = np.zeros(SHAPE[1:], np.uint8)
        frame[413:423, 531:541] = [200, 30, 0]
        report = compare(
            np.broadcast_to(frame, SHAPE),
            np.broadcast_to(np.roll(frame, 2, axis=1), SHAPE),
        )
        self.assertEqual(report["delta"]["setup_x_px"], 2)
        self.assertIsNone(report["delta"]["rise_at_16ms_px"])
        self.assertEqual(report["synthetic"]["metrics"]["flight_count"], 0)
        with self.assertRaises(ValueError):
            measure(frame)
