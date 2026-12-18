"""Baked grip checks use the procedural meshes and a synthetic pose only."""

import json
import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path

import numpy as np

from vision.omni_grasp import _crossings, audit, prepare


@unittest.skipUnless(
    find_spec("scipy") and find_spec("skimage"), "grip bake dependencies"
)
class GraspTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        folder = tempfile.TemporaryDirectory()
        cls.addClassCleanup(folder.cleanup)
        cls.path = Path(folder.name) / "grasp.npz"
        prepare(cls.path)

    def test_crossing_detector_distinguishes_close_from_piercing(self):
        vertices = np.array([[0.0, 0, -1], [0, 0, 1], [0, 2, 0]])
        others = np.array([[[-1, -1, 0], [1, -1, 0], [0, 1, 0]]], float)
        faces = np.array([[0, 1, 2]])
        self.assertEqual(_crossings(vertices, faces, others), 1)
        self.assertEqual(_crossings(vertices, faces, others + [0, 0, 1.01]), 0)

    def test_final_pads_cover_grip_and_each_other_without_crossing(self):
        result = audit(self.path)
        json.dumps(result, allow_nan=False)
        self.assertEqual(result["skin_edge_crossings"], 0)
        distances = result["finger_envelope_gap_mm"]
        self.assertEqual(len(distances), 9)
        self.assertNotIn("TrailLittle", distances)
        for name, gap in distances.items():
            self.assertTrue(0 < gap < 0.15, (name, gap))
        for attachment in ("little_glove_gap_mm", "thumb_palm_gap_mm"):
            self.assertTrue(0.1 < result[attachment] < 0.6)

    def test_nail_plates_seat_against_baked_fingertips(self):
        from scipy.spatial import cKDTree

        from vision.omni_hands import _fit_nails, _hold

        parts = _hold()
        with np.load(self.path, allow_pickle=False) as data:
            skin = data["Trailpoints"] * 1000
            normals = data["Trailnormals"]
        _fit_nails(parts, skin, normals)
        near = cKDTree(skin)
        for name in ("Little", "Ring", "Middle", "Index", "Thumb"):
            _, plate = parts["Trail" + name + "Nail"]
            points = plate.reshape(-1, 3)
            indices = near.query(points)[1]
            offset = np.sum((points - skin[indices]) * normals[indices], axis=1)
            # Recessed underside, visible crown, no floating plate.
            self.assertLess(offset.min(), -0.2)
            self.assertGreater(offset.max(), 0.2)
            self.assertLess(offset.max(), 1.3)
            self.assertLess(np.abs(offset).max(), 1.6)

    def test_closed_connected_shells_and_no_shaft_intrusion(self):
        from scipy.sparse import csr_matrix
        from scipy.sparse.csgraph import connected_components

        with np.load(self.path, allow_pickle=False) as data:
            for side in ("Lead", "Trail"):
                p = data[side + "points"] * 1000
                f = data[side + "faces"]
                edges = csr_matrix(
                    (np.ones(f.size), (f.ravel(), np.roll(f, 1, axis=1).ravel())),
                    shape=(len(p), len(p)),
                )
                self.assertEqual(connected_components(edges, directed=False)[0], 1)
                self.assertEqual((edges != edges.T).nnz, 0)
                self.assertEqual(edges.max(), 1)
                # For every face, project every vertex onto the same
                # outward radial line through its centre. A lower bound
                # on all three projections bounds the whole triangle.
                tri = p[f, :2]
                axis = tri.mean(1)
                axis /= np.linalg.norm(axis, axis=1)[:, None]
                self.assertGreater(np.einsum("ijk,ik->ij", tri, axis).min(), 14.315)

    @unittest.skipUnless(find_spec("pxr"), "requires OpenUSD")
    def test_baked_hands_stay_on_the_actual_animated_winding(self):
        from pxr import Usd, UsdGeom
        from scipy.spatial import cKDTree

        from vision.omni_equipment import club_spec
        from vision.omni_hands import attach_hands
        from vision.omni_stage import build_stage

        stage = Usd.Stage.CreateNew(str(self.path.with_suffix(".usda")))
        spec = club_spec("7i")
        plan = dict(
            length=spec["shaft_span_m"],
            club="7i",
            tee=0,
            smooth_grip=True,
            equipment=spec,
            scene=dict(
                seed=7,
                ball="white",
                finish="chrome",
                environment="simulator",
                lighting="cool-led",
                disturbance="none",
            ),
            camera=dict(
                width=960, height=540, focal=900, eye=[-2, 0, 1], matrix=np.eye(3)
            ),
        )
        club = build_stage(stage, plan)
        arms = attach_hands(stage, plan)
        cord = UsdGeom.BasisCurves.Get(stage, "/World/Shaft/Cord")
        centers = np.array(cord.GetPointsAttr().Get())
        width = cord.GetWidthsAttr().Get()[0]
        for tick, shaft in enumerate(([0, 0, 1], [0.6, 0, 0.8], [0, -1, 0])):
            pose = dict(
                head=np.zeros(3),
                ball=np.zeros(3),
                socket=[tick * 0.15, 0.13, tick * 0.31],
                shaft=shaft,
                face=np.eye(3),
                spin=np.eye(3),
            )
            club(pose, tick)
            arms(pose, tick)
            cache = UsdGeom.XformCache(tick)
            for side in ("Lead", "Trail"):
                prim = stage.GetPrimAtPath("/World/Hands/" + side)
                transform = np.array(
                    cache.GetLocalToWorldTransform(cord.GetPrim())
                    * cache.GetLocalToWorldTransform(prim).GetInverse()
                )
                local = centers @ transform[:3, :3] + transform[3, :3]
                points = np.array(prim.GetAttribute("points").Get())
                nearest = cKDTree(points).query(local)[0].min() - width / 2
                self.assertTrue(0 < nearest < 0.00025, (side, tick, nearest))
