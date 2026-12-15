import unittest

from vision.contrast_benchmark import combine


class FusionTest(unittest.TestCase):
    def setUp(self):
        self.settings = {"shot": {"grams": 45.93}}
        self.candidate = [80.0, 14.0, 1.0]
        self.contrast = {
            "inputs_sha256": "abc",
            "predictions": {"shot": self.candidate},
            "details": {"shot": [9, 0.02, 0.59]},
        }
        self.base = {"inputs_sha256": "abc", "predictions": {"shot": None}}

    def read(self, policy="gated"):
        return combine(self.contrast, self.base, self.settings, policy=policy)[
            "predictions"
        ]["shot"]

    def test_gate_boundaries(self):
        self.assertEqual(self.read(), self.candidate)
        for count, error in [
            (8, 0.01),
            (9, 0.6),
            (10, None),
            (12, float("nan")),
            (12, -1),
        ]:
            self.contrast["details"]["shot"] = [count, 0.02, error]
            self.assertIsNone(self.read())
            self.assertIsNone(self.read("blend"))
            self.assertEqual(self.read("fallback"), self.candidate)
        self.assertIsNone(self.base["predictions"]["shot"])

    def test_blend_requires_agreement_and_only_changes_new_output(self):
        original = [83.0, 12.5, -0.5]
        self.base["predictions"]["shot"] = original.copy()
        self.assertEqual(self.read(), original)
        self.assertEqual(self.read("blend"), [82.25, 12.875, -0.125])
        self.assertEqual(self.base["predictions"]["shot"], original)
        self.candidate[2] += 0.01
        self.assertEqual(self.read("blend"), original)
        self.contrast["predictions"]["shot"] = None
        self.assertEqual(self.read("blend"), original)

    def test_foam_and_missing_evidence(self):
        self.settings["shot"]["grams"] = 13
        self.assertIsNone(self.read())
        self.assertIsNone(self.read("blend"))
        self.settings["shot"]["grams"] = 45.93
        self.contrast["predictions"]["shot"] = None
        self.assertIsNone(self.read())
        self.contrast["details"].clear()
        with self.assertRaises(ValueError):
            self.read()
        with self.assertRaises(ValueError):
            self.read("typo")
