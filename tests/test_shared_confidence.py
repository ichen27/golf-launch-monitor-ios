import shutil
import unittest
from types import SimpleNamespace

import numpy as np

from vision.shared_confidence import confidence, simulated_confidence
from vision.shared_data import VIEWS, generate


class CameraWeights(unittest.TestCase):
    def setUp(self):
        self.tags = np.full((4, 10), "estimated", dtype="U12")
        self.error = np.full(self.tags.shape, np.nan)

    def test_view_and_field_are_both_required(self):
        weights = confidence(VIEWS, self.tags, self.error)
        self.assertGreater(weights[0, 3], weights[0, 6])
        self.assertGreater(weights[3, 6], weights[3, 3])
        self.assertGreater(weights[3, 6], weights[0, 6])
        self.assertTrue(np.isnan(weights[1, 6:8]).all())
        self.assertTrue(np.isnan(weights[2, [5, 7, 9]]).all())
        self.assertTrue(np.isnan(weights[3, 5]))
        self.assertTrue(np.isfinite(weights[:, :3]).all())
        with self.assertRaises(ValueError):
            confidence(VIEWS, self.tags[:, :-1], self.error)
        with self.assertRaises(ValueError):
            confidence(VIEWS, self.tags, self.error, self.error[:, :-1])

    def test_track_changes_are_local_and_bad_estimates_never_raise_trust(self):
        self.error[1, 3:6] = [1, 3, 6]
        old = confidence(VIEWS, self.tags, self.error)
        self.assertGreater(old[1, 3], old[1, 4])
        self.assertAlmostEqual(old[1, 4], 0.5)
        self.assertLess(old[1, 5], old[1, 4])
        quality = np.full_like(self.error, np.nan)
        quality[1, 3] = 0.4
        quality[2, 3] = 0
        quality[3, 6] = 1.2
        expected = old.copy()
        expected[1, 3] *= 0.4
        expected[2, 3] = 0
        np.testing.assert_allclose(
            confidence(VIEWS, self.tags, self.error, quality), expected
        )

    def test_no_inference_from_unsupported_or_derived_fields(self):
        baseline = confidence(VIEWS, self.tags, self.error)
        self.tags[2, 6] = "projected"
        self.tags[2, 8] = "missing"
        self.tags[0, 3:] = "inferred"
        self.error[:, :] = 0
        self.error[0, 3] = 1.0e-6
        self.error[3, 5] = 0.1
        result = confidence(VIEWS, self.tags, self.error)
        self.assertLess(result[2, 6], baseline[2, 6])
        self.assertTrue(np.isnan(result[2, 8]))
        self.assertTrue(np.isnan(result[0, 3:]).all())
        self.assertTrue(np.isnan(result[3, 5]))

    @unittest.skipUnless(shutil.which("node"), "requires the JS impact engine")
    def test_fresh_simulation_provides_support_independent_of_outcomes(self):
        data = generate("dev3", 264)
        short = generate("dev3", 44)
        other = generate("dev3", 264, offset=True)
        # Reuse the complete panel's quality when choosing other contact laws.
        np.testing.assert_array_equal(data.quality, other.quality)
        np.testing.assert_array_equal(data.quality[: len(short.seed)], short.quality)
        self.assertTrue(
            np.isnan(data.quality[np.isin(data.source, ["missing", "inferred"])]).all()
        )
        # No labels, sampled measurements, spin, seed or strike outcomes.
        stripped = SimpleNamespace(
            view=data.view, source=data.source, sigma=data.sigma, quality=data.quality
        )
        weights = simulated_confidence(stripped)
        np.testing.assert_array_equal(weights, simulated_confidence(data))
        self.assertTrue(
            np.isnan(weights[np.isin(data.source, ["missing", "inferred"])]).all()
        )
        for view in VIEWS:
            self.assertGreater(np.nanstd(weights[data.view == view, 3]), 0.05)
        self.assertTrue(np.isnan(generate("dev2", 44).quality).all())
