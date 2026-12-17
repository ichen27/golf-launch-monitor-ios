import unittest

import numpy as np

from vision.paired_spin_review import evidence


class ImpactInputTests(unittest.TestCase):
    def test_lead_projections_remain_projections(self):
        record = dict(face_deg=4, lateral_mm=-3, club_mps=32)
        a = evidence("Lead", record)
        self.assertEqual(a[2][6], "projected")
        self.assertEqual(a[2][8], "projected")
        for x, y in zip(
            a,
            evidence("Lead", dict(record, truth=dict(club="Driver"), spin_rpm=3500)),
            strict=True,
        ):
            np.testing.assert_array_equal(x, y)

    def test_trail_discards_unsupported_angles(self):
        club = dict(speed=90, count=8, speedError=4, path=0, attack=1)
        x, e, s = evidence("Trail", dict(club=club))
        self.assertEqual(x[3], 90)
        self.assertEqual(e[3], 4)
        self.assertTrue(np.isnan(x[4:]).all())
        self.assertTrue(
            np.isnan(evidence("Trail", dict(club=dict(club, count=2)))[0][3])
        )

    def test_behind_launch_fallback_is_not_independent(self):
        st = [0] * 128
        st[56] = 1
        r = dict(station=st, values=list(range(12)))
        self.assertEqual(evidence("Behind", r)[2][3], "estimated")
        st[39] = 1
        self.assertEqual(evidence("Behind", r)[2][3], "inferred")
        self.assertTrue(np.isnan(evidence("Behind", dict(station=None))[0]).all())
