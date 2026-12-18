"""Checks for the single-swing 3D review export. All motion here is synthetic."""

import base64
import hashlib
import json
import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path
from unittest.mock import patch

import numpy as np
from scipy.spatial.transform import Rotation

from vision import swing_orbit
from vision.swing_orbit import measures, phases, sample, triangles
from vision.video_club_assets import make_character, make_equipment
from vision.video_club_export import write
from vision.video_swing_rig import _PARENT, _positions

EVENTS = {f"P{i + 1}": i for i in range(10)}


class ReviewData(unittest.TestCase):
    def test_events_are_indexed_and_strictly_ordered(self):
        self.assertEqual(phases(EVENTS, 11), list(range(10)))
        for changes in ({"P7": 7}, {"P1": -1}, {"P2": True}, {"P10": 10}, {"P11": 11}):
            with self.assertRaises(ValueError):
                phases(EVENTS | changes, 10)

    def test_private_self_contained_export(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            out = root / "orbit.html"
            (root / "build").mkdir()
            library = root / "build/three.min.js"
            notice = root / "LICENSE"
            library.write_text("/* trusted script example */")
            notice.write_text("example license")
            data = {"name": "</script><script>unexpected()</script>"}
            with (
                patch.object(swing_orbit, "sample", return_value=data),
                patch.multiple(
                    swing_orbit,
                    SCRIPT=hashlib.sha256(library.read_bytes()).hexdigest(),
                    LICENSE=hashlib.sha256(notice.read_bytes()).hexdigest(),
                ),
            ):
                swing_orbit.export(None, EVENTS, root, out)
                text = out.read_text()
                self.assertIn("connect-src 'none'", text)
                self.assertIn("example license", text)
                self.assertNotIn(data["name"], text)
                payload = text.split('id="data">', 1)[1].split("</script>", 1)[0]
                self.assertEqual(json.loads(payload), data)
                with self.assertRaises(FileExistsError):
                    swing_orbit.export(None, EVENTS, root, out)
                library.write_text("altered library")
                with self.assertRaisesRegex(ValueError, "unmodified"):
                    swing_orbit.export(None, EVENTS, root, root / "other.html")
                self.assertFalse((root / "other.html").exists())

    def test_fixed_plane_and_turn_convention(self):
        # Three frames with a forward-leaning shaft. The angle in the
        # down-the-line view is 60°, steeper than the true elevation.
        xyz = np.zeros((3, len(_PARENT), 3))
        xyz[:, 0, 0] = [0, -0.02, 0.07]
        for idx, yaw in [(6, [0, -85, 17]), (13, [0, -35, 34])]:
            axis = Rotation.from_euler("y", yaw, degrees=True).apply([0.2, 0, 0])
            mid = xyz[:, 0] + ([0, 0.4, 0.4] if idx == 6 else [0, 0, 0])
            xyz[:, idx] = mid + axis
            xyz[:, idx + 4] = mid - axis
        for idx in [6, 10]:
            xyz[:, idx + 1] = xyz[:, idx] - [0, 0.3, 0]
            xyz[:, idx + 2] = xyz[:, idx + 1] - (
                [0, 0.3, 0] if idx == 6 else [0.3, 0, 0]
            )
        shaft = np.tile([0.3, np.sqrt(3) / 2, -0.5], (3, 1))
        head = np.array([[0.2, 0.2, 1], [-0.4, -0.2, 1], [0.1, 0, 1]])
        info = measures(xyz, shaft, head, 0, 2)
        self.assertAlmostEqual(info["angle"], 60)
        self.assertAlmostEqual(np.dot(info["normal"], shaft[2]), 0)
        values = info["series"]
        self.assertLess(values["shaft_deg"][2], 60)
        for key, expected in dict(
            plane_cm=[10, -10, 0],
            shoulders_deg=[0, -85, 17],
            pelvis_deg=[0, -35, 34],
            spine_deg=45,
            lead_deg=0,
            trail_deg=90,
            shift_cm=[0, -2, 7],
        ).items():
            np.testing.assert_allclose(values[key], expected, atol=1e-5)
        with self.assertRaises(ValueError):
            measures(xyz, -shaft, head, 0, 2)

    def test_mesh_conversion_avoids_crossing_faces(self):
        faces = triangles([3, 4, 5], np.arange(12))
        np.testing.assert_array_equal(
            faces, [[0, 1, 2], [3, 4, 5], [3, 5, 6], [7, 8, 9], [7, 9, 10], [7, 10, 11]]
        )
        with self.assertRaises(ValueError):
            triangles([3], np.arange(4))


class GripData(unittest.TestCase):
    def setUp(self):
        # Five synthetic chains on each wrist. Opening rotates each set of
        # links around its own root, independently of the animated equipment.
        self.frame = {
            key: [] for key in ("names", "parents", "role", "xyz_m", "radius_m")
        }
        for offset, sign in [(0, 1), (25, -1)]:
            for j in range(25):
                digit, segment = divmod(j, 5)
                root = j == 0
                role = (
                    "wrist" if root else ("base", "mcp", "pip", "dip", "tip")[segment]
                )
                if digit == 0 and not root:
                    role = ("base", "mcp", "ip", "tip")[j - 1]
                i = offset + j
                self.frame["names"].append(f"Joint{i}")
                self.frame["role"].append(role)
                self.frame["parents"].append(
                    -1 if root else offset if role == "base" else i - 1
                )
                self.frame["xyz_m"].append(
                    [sign * (0.03 + segment * 0.016), digit * 0.008, 0.02 * sign]
                )
                self.frame["radius_m"].append(0.004)
        xyz = np.array(self.frame["xyz_m"])
        open_rotations = Rotation.from_euler("z", np.linspace(0, 1, 31)).as_matrix()
        roots = xyz[[0, 25]]
        origin = np.repeat(roots, 25, axis=0)
        self.trial = (xyz - origin) @ open_rotations.transpose(0, 2, 1) + origin
        self.frame["open_xyz_m"] = self.trial.tolist()
        self.matrices = np.tile(np.eye(4), (8, 1, 1))
        self.matrices[:, :3, :3] = Rotation.from_euler(
            "y", np.linspace(0, 2, 8)
        ).as_matrix()
        self.matrices[:, 3, :3] = [0.1, 0.4, 0.6]
        self.wrists = roots @ self.matrices[:, :3, :3] + self.matrices[:, None, 3, :3]

    def test_links_reconstruct_every_hand_landmark(self):
        result = swing_orbit.hand_frame(self.frame, self.matrices, self.wrists)
        child = result["child"]
        self.assertEqual(len(child), 48)
        vectors = np.asarray(result["unit_vector"])
        np.testing.assert_allclose(np.linalg.norm(vectors, axis=1), 1)
        xyz = np.asarray(result["xyz_m"])
        delta = vectors * np.asarray(result["length_m"])[:, None]
        np.testing.assert_allclose(
            xyz[np.asarray(result["parents"])[child]] + delta, xyz[child], atol=1e-8
        )
        np.testing.assert_allclose(np.asarray(result["open_xyz_m"])[0], xyz)

    def test_bad_topology_and_separated_wrist_are_rejected(self):
        parents = self.frame["parents"].copy()
        parents[26] = 0
        with self.assertRaisesRegex(ValueError, "hierarchy"):
            swing_orbit.hand_frame(
                self.frame | {"parents": parents}, self.matrices, self.wrists
            )
        self.wrists[-1, 1, 2] += 0.001
        with self.assertRaisesRegex(ValueError, "wrist"):
            swing_orbit.hand_frame(self.frame, self.matrices, self.wrists)

    def test_finger_test_cannot_stretch_links_or_move_wrists(self):
        for index in [0, 29, 49]:
            trial = self.trial.copy()
            trial[17, index, 0] += 0.03
            with self.assertRaisesRegex(ValueError, "finger test"):
                swing_orbit.hand_frame(
                    self.frame | {"open_xyz_m": trial.tolist()},
                    self.matrices,
                    self.wrists,
                )


@unittest.skipUnless(find_spec("pxr"), "OpenUSD required")
class StageSampling(unittest.TestCase):
    def test_csv_and_3d_payload_reconstruct_the_same_face(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            player = root / "body.usdc"
            tool = root / "iron.usdc"
            clip = root / "animated" / "Swing.usdc"
            make_character(player, "pine", False)
            palms = {}
            for side in ("Lead", "Trail"):
                palms[side + "points"] = np.eye(3) * 0.01
                palms[side + "faces"] = np.array([[0, 1, 2]])
                palms[side + "normals"] = np.eye(3)
            np.savez(root / "hands.npz", **palms)
            make_equipment(tool, "7i", False, root / "hands.npz")
            world = np.tile(np.eye(3), (10, len(_PARENT), 1, 1))
            joints = _positions(np.tile([0, 0.84, 0], (10, 1)), world)
            center = np.tile([0, 0.76, 0.4], (10, 1))
            angles = np.arange(10) - 126
            rotation = Rotation.from_euler("x", angles, degrees=True)
            write(clip, player, tool, 240, joints, world, center, rotation.as_matrix())
            data = sample(clip, EVENTS)

            def decode(key):
                return np.frombuffer(base64.b64decode(data[key]), "<f4").reshape(10, -1)

            face = Rotation.from_quat(decode("rotation")).apply(data["face"]) + decode(
                "grip"
            )
            np.testing.assert_allclose(face, decode("head"), atol=1e-6)
            pos = data["columns"].index("Clubhead_x_m")
            np.testing.assert_allclose(
                face, decode("data")[:, pos : pos + 3], atol=1e-6
            )
            self.assertAlmostEqual(data["guide"]["angle"], 60, places=5)
            self.assertEqual(data["fps"], 240)
            self.assertGreater(data["limits"][0], 0)
            self.assertLess(data["limits"][1], -0.8)
            self.assertTrue(any("weights" in m for m in data["meshes"]))
            hands = [
                m for m in data["meshes"] if m["name"].startswith("/Equipment/Hands/")
            ]
            self.assertEqual(len(hands), 2)
            for hand in hands:
                self.assertEqual(len(base64.b64decode(hand["points"])), 3 * 3 * 4)
                self.assertEqual(len(base64.b64decode(hand["normals"])), 3 * 3 * 4)
            with self.assertRaisesRegex(ValueError, "timing"):
                sample(clip, EVENTS, {"impact": 5})
