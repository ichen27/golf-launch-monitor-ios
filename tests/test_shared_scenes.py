import unittest
from types import SimpleNamespace

import numpy as np

from vision import range_views, swing_stage
from vision import shared_scenes as scene


class SharedScenesTest(unittest.TestCase):
    def test_match_all_three_range_cameras(self):
        cameras = range_views.cameras()
        stations = dict(scene.station_params())
        self.assertEqual(set(stations), set(scene.VIEWS))
        for name, (eye, look, focal, _) in stations.items():
            view = cameras[name.lower()]
            direction = np.subtract(look, eye)
            np.testing.assert_allclose(eye, np.asarray(view["eye"])[[1, 0, 2]])
            np.testing.assert_allclose(
                direction / np.linalg.norm(direction),
                np.asarray(view["matrix"])[2, [1, 0, 2]],
                atol=1e-12,
            )
            self.assertAlmostEqual(focal * view["width"] / 960, view["focal"])

    def test_flight_matches_range_until_indoor_cutoff(self):
        shot = dict(
            impact=324,
            fps=240,
            velocity_mps=[36.7, 12.44, 1.86],
            ball_m=[0.021, swing_stage.BALL_RADIUS, 0.795],
        )
        for tick in (4, 251, *range(323, 337)):
            p = swing_stage.ball_position(shot, tick)
            x, _, z = shot["ball_m"]
            np.testing.assert_allclose(
                scene.flight(shot, tick), (p[2] - z, p[0] - x, p[1])
            )
        self.assertIsNone(scene.flight(shot, 337))
        self.assertIsNone(scene.flight(shot, 592))

    def test_reject_partial_import(self):
        with self.assertRaisesRegex(ValueError, "27 original"):
            scene._check_actor({})

    def test_reject_detached_hands(self):
        objects = {str(i): SimpleNamespace(type="MESH") for i in range(27)}
        objects.update(
            Hands=SimpleNamespace(type="EMPTY", parent=None),
            Equipment=SimpleNamespace(type="EMPTY"),
        )
        with self.assertRaisesRegex(ValueError, "attachment: Hands"):
            scene._check_actor(objects)
