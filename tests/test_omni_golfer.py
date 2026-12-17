"""Check compact body sampling, handedness and USD animation without RTX."""

import json
import os
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision.engine_video import read_events
from vision.omni_golfer import _PARTS, _surface, attach_golfer, sample_golfer
from vision.omni_pilot import pose_at
from vision.omni_stage import pose_transforms
from vision.whole_motion import WholeSwing
from vision.whole_render import player

STYLE = dict(
    shirt=[0.09, 0.31, 0.45],
    skin=[0.42, 0.21, 0.12],
    trousers=[0.02, 0.06, 0.09],
)


class ExampleSwing:
    """Exercise the built-in body solver with a synthetic, moving grip."""

    body = WholeSwing.body
    chip, wood, scale = False, True, 1.0
    lift = np.zeros(3)

    def motion(self, t):
        pose = np.zeros(22)
        pose[:3] = [t * 0.5, -0.6, 0.85 + t * 0.7]
        pose[9:12] = [0, -0.6, 0.8]
        pose[18:20] = [0.2 + t, 0.15 + t]
        return pose


class GolferTests(unittest.TestCase):
    def test_round_trip_ring_positions_and_planted_shoes(self):
        swing = ExampleSwing()
        for t in (-0.02, 0, 0.46):
            sample = sample_golfer(swing, t, STYLE)
            raw = json.dumps(sample, allow_nan=False)
            self.assertLess(len(raw) * 16 * 16, 20_000_000)
            ends = sample["ends"]
            xyz, normals = _surface(json.loads(raw), ends)
            np.testing.assert_allclose(np.linalg.norm(normals, axis=1), 1)
            source, _ = player(*swing.body(t), swing.scale, np.sqrt(STYLE["shirt"]))
            expected = source[:, :, :3].reshape(-1, 3) * [1, -1, 1]
            above_shoes = expected[:, 2] > 0.5
            np.testing.assert_allclose(
                xyz[above_shoes], expected[above_shoes], atol=1.3e-5
            )
            for side in (-1, 1):
                self.assertAlmostEqual(
                    xyz[xyz[:, 0] * side > 0, 2].min(), 0, delta=1.3e-5
                )

    @unittest.skipUnless(os.getenv("ARC_LAB_ROOT"), "Requires Arc Lab replay")
    def test_lead_glove_stays_on_arc_grip(self):
        event = read_events(Path("examples/engine-video/event.jsonl"))[0]
        event["path"].append([2.1, *event["path"][-1][1:]])
        swing = WholeSwing(event, Path(os.environ["ARC_LAB_ROOT"]))
        for t in (swing.events["top"], -0.01, 0, 0.02, 0.42):
            sample = sample_golfer(swing, t, STYLE)
            xyz, _ = _surface(sample, sample["ends"])
            joints, _ = swing.body(t)
            shaft = pose_transforms(pose_at(swing, t), True)[2]
            # The lead glove and bare hand are the penultimate strips of
            # their respective limbs. Check both centres in USD space.
            parts = np.split(
                xyz.reshape(len(sample["rings"]), -1, 3),
                np.array(sample["ends"][:-1]) + 1,
            )
            for wrist, i in (("leftWrist", _PARTS.index("Glove")), ("rightWrist", -2)):
                center = parts[i].mean(axis=(0, 1))
                np.testing.assert_allclose(
                    center, joints[wrist] * [1, -1, 1], atol=1e-5
                )
                offset = center - shaft[3, :3]
                self.assertLess(np.linalg.norm(np.cross(offset, shaft[2, :3])), 0.014)
                self.assertTrue(0 < swing.grip_length - offset @ shaft[2, :3] < 0.25)

    def test_bad_topology_and_colors(self):
        sample = sample_golfer(ExampleSwing(), 0, STYLE)
        sample["rings"].pop()
        with self.assertRaises(ValueError):
            _surface(sample, sample["ends"])
        with self.assertRaises(ValueError):
            sample_golfer(ExampleSwing(), 0, dict(STYLE, shirt=[0, np.nan, 1]))

    @unittest.skipUnless(find_spec("pxr"), "optional OpenUSD check")
    def test_authored_materials_and_shape_animation(self):
        from pxr import Usd, UsdGeom, UsdShade

        stage = Usd.Stage.CreateInMemory()
        poses = [
            dict(golfer=sample_golfer(ExampleSwing(), t, STYLE)) for t in (0, 0.03)
        ]
        plan = dict(scene=dict(golfer=STYLE), frames=[poses])
        update = attach_golfer(stage, plan)
        for i, pose in enumerate(poses):
            update(pose, time=i)
        mesh = UsdGeom.Mesh.Get(stage, "/World/Golfer")
        points = mesh.GetPointsAttr()
        self.assertEqual(points.GetTimeSamples(), [0, 1])
        self.assertFalse(np.array_equal(points.Get(0), points.Get(1)))
        self.assertEqual(mesh.GetNormalsInterpolation(), "vertex")
        subsets = UsdShade.MaterialBindingAPI(mesh).GetMaterialBindSubsets()
        ids = np.concatenate([s.GetIndicesAttr().Get() for s in subsets])
        np.testing.assert_array_equal(
            np.sort(ids), np.arange(len(mesh.GetFaceVertexCountsAttr().Get()))
        )
        for part in ("Shirt", "Skin", "Trousers"):
            shader = UsdShade.Shader.Get(stage, f"/World/Looks/Golfer{part}/Surface")
            np.testing.assert_allclose(
                shader.GetInput("diffuseColor").Get(), STYLE[part.lower()]
            )
