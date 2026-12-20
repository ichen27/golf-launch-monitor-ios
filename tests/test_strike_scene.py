import unittest
from dataclasses import replace
from importlib.util import find_spec

import numpy as np

from vision.strike_scene import FPS, FRAMES, LEAD, PANELS, make_shot, render


class StrikeSceneTests(unittest.TestCase):
    def test_panel_coverage_and_independent_seed_space(self):
        for panel in PANELS:
            shots = [make_shot(i, panel) for i in range(48)]
            self.assertEqual(shots[0], make_shot(0, panel))
            self.assertEqual({s.club for s in shots}, {"driver", "iron"})
            self.assertEqual({s.dim for s in shots}, {False, True})
            self.assertEqual({s.marked for s in shots}, {False, True})
            if panel == "foam":
                self.assertEqual({s.grams for s in shots}, {4, 7, 9, 13})
            for shot in shots:
                self.assertGreater(shot.texture_seed, 11_000_000)
                self.assertEqual(shot.speed_mps == 0, panel == "whiff")
                self.assertGreater(shot.club_mps, 0)
                self.assertLess(shot.readout, 1 / FPS)
                self.assertGreater(shot.impact_seconds, 0.12)
                self.assertGreater((FRAMES - 1) / FPS - shot.impact_seconds, 0.09)
        with self.assertRaises(ValueError):
            make_shot(4, "unrecognized")

    def test_contact_location_and_spin_conventions(self):
        for panel in ("core", "stress", "foam"):
            shot = make_shot(10, panel)
            swing = shot.swing()
            ball, _, face, basis, shaft = swing.pose(0)
            np.testing.assert_allclose(
                (ball - face) @ basis,
                [swing.radius, shot.lateral_mm / 1000, shot.height_mm / 1000],
                atol=1e-9,
            )
            self.assertLess(shaft[1], 0)
            self.assertGreater(shaft[2], 0)
            self.assertAlmostEqual(swing.omega, np.pi * shot.spin_rpm / 30)
            yaw = np.radians(shot.azimuth_deg)
            right = [-np.sin(yaw), np.cos(yaw), 0.0]
            self.assertAlmostEqual(
                -swing.axis @ right, np.cos(np.radians(shot.axis_deg))
            )
        miss = make_shot(7, "whiff").swing()
        np.testing.assert_allclose(miss.pose(0.04)[0], miss.origin)
        self.assertGreater(np.linalg.norm(miss.pose(0)[2] - miss.origin), 0.08)


@unittest.skipUnless(find_spec("cv2"), "Optional OpenCV renderer")
class StrikeRasterTests(unittest.TestCase):
    @staticmethod
    def burst(shot, **kwargs):
        fov, x, y, frames = render(shot, **kwargs)
        selected = {
            i: frame
            for i, frame in enumerate(frames)
            if i in (0, LEAD, LEAD + 2, LEAD + 4, FRAMES - 1)
        }
        return fov, round(x), round(y), selected

    def test_luma_sequence_whiff_and_early_flight(self):
        for panel, tilt in [("whiff", 45), ("core", 58)]:
            shot = replace(make_shot(10, panel), marked=False, dim=False)
            fov, x, y, frames = self.burst(shot, tilt=tilt)
            self.assertTrue(60 < fov < 70)
            self.assertLess(abs(y - 269.5), 5)
            self.assertEqual(frames[0].shape, (540, 960))
            self.assertEqual(frames[0].dtype, np.uint8)
            self.assertEqual(len(frames), 5)
            near = np.s_[y - 12 : y + 13, x - 12 : x + 13]
            self.assertGreater(frames[0][near].max(), 195)
            if panel == "core":
                self.assertLess(frames[FRAMES - 1][near].max(), 180)
                self.assertGreater(frames[LEAD + 2][:, x + 60 :].max(), 210)
            else:
                self.assertGreater(frames[FRAMES - 1][near].max(), 195)
                # The club still passes through the scene.
                changes = np.abs(frames[0].astype(float) - frames[LEAD])
                self.assertGreater(np.count_nonzero(changes > 50), 75)

    def test_matched_controls_change_only_expected_frames(self):
        shot = replace(make_shot(10, "core"), marked=True)
        _, _, _, frames = self.burst(shot)
        controls = [
            self.burst(replace(shot, spin_rpm=0)),
            self.burst(replace(shot, readout=0)),
            self.burst(shot, shutter=1 / 1800),
        ]
        for _, _, _, altered in controls:
            np.testing.assert_array_equal(frames[0], altered[0])
            self.assertFalse(np.array_equal(frames[LEAD + 2], altered[LEAD + 2]))
        _, _, _, plain = self.burst(replace(shot, marked=False))
        self.assertGreater(plain[0].sum(), frames[0].sum())
