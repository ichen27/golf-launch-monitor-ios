import unittest

from vision.paired_score import classify, delta, values


class CameraComparison(unittest.TestCase):
    def test_all_attempts(self):
        shot = [120, 15, -5]
        self.assertEqual(classify(shot, [123, 13.5, -3.5]), "pass")
        self.assertEqual(classify(shot, [124, 15, -5]), "outside")
        self.assertEqual(classify(shot, [120, None, -5]), "no read")
        self.assertEqual(classify(None, [None] * 3), "quiet")
        self.assertEqual(classify(None, shot), "false launch")

    def test_measurement_units_and_origins(self):
        lead = values(
            "Lead", dict(speed_mps=44.704, club_mps=22.352, lateral_mm=8, face_deg=1)
        )
        self.assertAlmostEqual(lead[0], 100)
        self.assertAlmostEqual(lead[3], 50)
        self.assertIsNone(lead[8])
        self.assertIsNone(lead[6])
        self.assertEqual(delta("axis_deg", -179, 179), 2)
        self.assertIsNone(delta("toe_mm", None, 0))
        self.assertEqual(values("Trail", dict(orientation=[2, 3])), [None] * 12)
        self.assertEqual(values("Behind", dict(values=None)), [None] * 12)
