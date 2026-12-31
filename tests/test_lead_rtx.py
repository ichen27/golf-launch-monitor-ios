"""Camera and label invariants, independent of CUDA and of phone recordings."""

import json
import os
import unittest
from pathlib import Path

import numpy as np

from vision import (
    app_shutter,
    expansion_plan,
    flight_optics,
    omni_exposure,
    sweep_plan,
    video_club_assets,
)
from vision import lead_rtx as u


class LeadCamera(unittest.TestCase):
    def test_explicit_batches_keep_order_and_cannot_cross_packages(self):
        base, raised, high, driver = sorted(u.BAG_OFFSETS, key=u.BAG_OFFSETS.get)
        self.assertEqual(u.batches(driver, start=30000, size=1), [range(30000, 30001)])
        with self.assertRaises(ValueError):
            u.batches(high, start=29999, size=2)
        self.assertEqual(u.batches(base), [range(2)])
        self.assertEqual(
            u.batches(raised, start=10000, groups=2),
            [range(10000, 10002), range(10002, 10004)],
        )
        for ids in ("20387,20303", "[20387, 20303]"):
            self.assertEqual(
                u.batches(high, ids), [range(20387, 20388), range(20303, 20304)]
            )
        for bad in ("", "[]", "0,0", "5.0", "[true]", "-1", "10000", "[0, 20000]"):
            with self.subTest(indices=bad), self.assertRaises(ValueError):
                u.batches(base, bad)
        for options in ({"size": 2}, {"groups": 2}, {"start": 1}):
            with self.assertRaises(ValueError):
                u.batches(base, "1,2", **options)
        with self.assertRaises(ValueError):
            u.batches(raised, start=19999)
        with self.assertRaises(ValueError):
            u.batches("unknown")

    def test_high_tee_training_families(self):
        for club, heights in (
            ("Driver", [0.023, 0.027]),
            ("3W", [0.017, 0.019]),
            ("5W", [0.017, 0.019]),
        ):
            self.assertEqual(
                [sweep_plan.lead_tee(club, i, high=True) for i in (0, 1)], heights
            )
        self.assertEqual(u.SPLITS, ("train", "train", "dev", "test"))
        for i in range(4):
            self.assertEqual(
                sweep_plan.lead_tee("7i", i, high=True), sweep_plan.lead_tee("7i", i)
            )

    def test_dense_integration_preserves_pose_timing_and_motion(self):
        rows = [dict(id="s00_0", club="Driver", tee_m=0.023, venues=["Bay"])]
        refined = False
        for i in range(20000, 20020):
            row, default = u.scenario("Bay", i, rows)
            revised_row, dense = u.scenario("Bay", i, rows, dense=True)
            self.assertEqual(row, revised_row)
            count = dense.pop("shutter_samples")
            refined |= count > default.pop("shutter_samples")
            self.assertEqual(dense, default)
            offsets, weights = omni_exposure.schedule(
                540, dense["exposure_s"], dense["readout_s"], count
            )
            self.assertLessEqual(np.diff(offsets).max(), 0.000250001)
            np.testing.assert_allclose(weights.sum(axis=1), 1)
        self.assertTrue(refined)

    def test_extra_heights_preserve_each_delivery_family(self):
        for club in expansion_plan.CLUB_NAMES:
            varied = [sweep_plan.lead_tee(club, i) for i in range(4)]
            self.assertEqual(len(set(varied)), 4)
            self.assertNotIn(sweep_plan.TEE.get(club, 0), varied)
            self.assertTrue(0 < min(varied) <= max(varied) <= 0.027)
        with self.assertRaises(ValueError):
            sweep_plan.lead_tee("Driver", 4)

    def test_nominal_mount_and_restarts(self):
        rows = [
            dict(
                id=f"s{j:02}_{k}",
                club=club,
                tee_m=sweep_plan.TEE.get(club, 0),
                venues=u.VENUES if k or j else ["Fairway", "Range"],
            )
            for j, club in enumerate(expansion_plan.CLUB_NAMES)
            for k in range(4)
        ]
        seeds, colors, splits, heights, lights, controls = (
            set(),
            set(),
            {},
            set(),
            set(),
            set(),
        )
        for venue in u.VENUES:
            allowed = {r["id"] for r in rows if venue in r["venues"]}
            seen = set()
            for i in range(len(allowed)):
                row, setup = u.scenario(venue, i, rows)
                self.assertEqual((row, setup), u.scenario(venue, i, rows))
                self.assertNotIn(setup["seed"], seeds)
                seeds.add(setup["seed"])
                seen.add(row["id"])
                self.assertEqual(
                    splits.setdefault(row["id"], setup["split"]), setup["split"]
                )
                colors.add(setup["ball_color"])
                controls.add(setup["stationary"])
                heights.add(row["tee_m"])
                lights.add(setup["light"])
                c = setup["camera"]
                eye, matrix = np.array(c["eye"]), np.array(c["matrix"])
                np.testing.assert_allclose(matrix @ matrix.T, np.eye(3), atol=1e-8)
                self.assertGreater(np.linalg.det(matrix), 0)
                self.assertGreaterEqual(eye[2], 0.7)
                self.assertAlmostEqual(
                    np.rad2deg(2 * np.arctan(480 / c["focal"])), 106.20069885
                )
                rest = np.array([0.0, 0.0, u.r.RADIUS + row["tee_m"]])
                x, y, d = flight_optics.project(c, rest)
                self.assertTrue(240 <= x <= 420 and 200 <= y <= 365 and 7 <= d <= 16)
                native = dict(c, width=1920, height=1080, focal=2 * c["focal"])
                anchor = np.array([0.025, -0.72, u.r.RADIUS])
                coords = app_shutter.projected(
                    native, anchor + [0, 0, row["tee_m"]], anchor
                )
                np.testing.assert_allclose((coords - 0.5) / 2, [x, y], atol=1e-8)
                _, weights = omni_exposure.schedule(
                    540,
                    setup["exposure_s"],
                    setup["readout_s"],
                    setup["shutter_samples"],
                )
                np.testing.assert_allclose(weights.sum(axis=1), 1)
            self.assertEqual(seen, allowed)
        self.assertEqual(len(heights), 6)
        self.assertEqual(controls, {True, False})
        self.assertEqual(set(splits.values()), {"train", "dev", "test"})
        self.assertEqual(colors, set(u.COLORS))
        self.assertEqual(lights, set(u.sweep.LEVELS))

    def test_rolling_exposure_center_agrees_with_rendered_row(self):
        c = u.camera(np.random.default_rng(44), 0)

        def path(t):
            return np.array([0.14, 0.005, 0.032]) * t + [0, 0, u.r.RADIUS]

        for readout in (0, 0.003, -0.003):
            xyz, xy, mid = u.at_row(c, 2, readout, path)
            np.testing.assert_allclose(xyz, path(mid))
            np.testing.assert_allclose(xy, flight_optics.project(c, xyz))
            self.assertAlmostEqual(
                mid, 2 + 240 * readout * ((xy[1] + 0.5) / 540 - 0.5), places=5
            )
        _, xy, _ = u.at_row(c, 2, 0, lambda t: np.array(c["eye"]) - c["matrix"][2])
        self.assertLess(xy[0], 0)

    def test_face_table_comes_from_rendered_tool(self):
        self.assertEqual(u.r.digest(u.FACE_TABLE), u.FACE_HASH)
        centers = json.loads(u.FACE_TABLE.read_text())
        self.assertEqual(set(centers), set(expansion_plan.CLUB_NAMES))
        for club, point in centers.items():
            np.testing.assert_allclose(
                video_club_assets.sweet_spot(club, False), point, atol=1e-9
            )

    def test_full_range_chroma(self):
        gray = np.full((4, 6, 3), 143, np.uint8)
        np.testing.assert_array_equal(u.chroma(gray), np.full((2, 3, 2), 128, np.uint8))
        gray[:2, :2] = [255, 0, 0]
        np.testing.assert_array_equal(u.chroma(gray)[0, 0], [85, 255])

    @unittest.skipUnless(
        os.environ.get("LEAD_SCENE_PACKAGE"), "needs checked private USD package"
    )
    def test_pose_and_rigid_club_using_usd(self):
        from pxr import Usd

        folder = Path(os.environ["LEAD_SCENE_PACKAGE"]).resolve()
        rows = u.sweep.checked(folder, lead=True)[2]
        for venue in u.VENUES:
            stage = Usd.Stage.CreateInMemory()
            state = u.r.setup(
                stage,
                folder / "Release",
                venue,
                u.sweep.scenario(venue, 0, rows)[1]["cameras"],
            )
            for i in [0, 8 - 2 * u.VENUES.index(venue)]:
                row, setup = u.scenario(venue, i, rows)
                pose, center, contact, objects = u.sweep.place(
                    stage,
                    folder,
                    state,
                    venue,
                    row,
                    dict(setup, cameras={"lead": setup["camera"]}),
                    f"test{i}",
                )
                labels = u.annotations(
                    folder, row, setup, objects[0], state[1], center, list(u.TICKS)
                )
                balls = np.array(labels["centers_m"])
                np.testing.assert_allclose(
                    balls[0], [0, 0, u.r.RADIUS + row["tee_m"]], atol=1e-7
                )
                self.assertEqual(setup["stationary"], i != 0)
                if setup["stationary"]:
                    self.assertIsNone(contact)
                    np.testing.assert_allclose(
                        balls, np.tile(balls[0], (len(u.TICKS), 1))
                    )
                else:
                    self.assertGreater(np.linalg.norm(balls[15] - balls[0]), 0.09)
                # Render the very same time as a near-impact label, including
                # the local transform used to move the golfer for a miss.
                tick = labels["club_row_ticks"][12] - setup["impact_tick"] + u.r.IMPACT
                pose(tick)
                xf = stage.GetPrimAtPath(str(objects[0].GetPath()) + "/Club")
                world = np.asarray(
                    xf.GetAttribute("xformOp:transform").Get()
                ) @ np.asarray(objects[0].GetLocalTransformation())
                point = (
                    np.r_[video_club_assets.sweet_spot(row["club"], False), 1] @ world
                )
                np.testing.assert_allclose(
                    (point[:3] - state[1]) * u.r.SIGN + [0, 0, u.r.RADIUS],
                    labels["club_m"][12],
                    atol=1e-7,
                )
