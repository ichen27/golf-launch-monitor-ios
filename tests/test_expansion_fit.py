import hashlib
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision import expansion_fit as fit
from vision import flight_optics, flight_study, omni_eval


def _clip(venue, view, index):
    ident = list(fit.CLUB)[index]
    camera, _, _ = flight_optics.sample(111, view)
    _, steps, _ = flight_optics.sample(111 + index, view)
    centers = steps[:, 2].copy()
    centers[:3] = fit.REST  # RTX strikes line up exactly with tick 0.
    return dict(
        id=ident,
        club=fit.CLUB[ident],
        view=view,
        venue=venue,
        file=f"{venue}-{ident}-{view}.npz",
        light=fit.LIGHTS[index % len(fit.LIGHTS)],
        camera=camera,
        centers_m=centers.tolist(),
        first_contact_tick=26.2 if venue in ("Home", "Bay") else None,
        sha256=hashlib.sha256((venue + view).encode()).hexdigest(),
    )


class ExpansionFitTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name).resolve()
        self.field = self.folder / "phone.jsonl"
        self.phone = dict(
            dataset="field",
            version="v1",
            event_id="one",
            family_id="phone",
            split="dev",
            modality="phone",
            view="lead",
            day="2026-12-20",
        )
        self.field.write_text(json.dumps(self.phone))
        self.manifest = dict(
            schema="dimple-rtx-expansion-v1",
            probe=False,
            renderer="PathTracing",
            spp=2,
            shutter_samples=3,
            clock_hz=240,
            exposure_s=0.001,
            readout_s=0.0,
            scene=dict(
                release=omni_eval.RELEASE,
                rig=omni_eval.RIG_ID,
                components=omni_eval.PINNED,
            ),
            clips=[
                _clip(venue, view, i)
                for i, venue in enumerate(omni_eval.VENUES)
                for view in fit.VIEWS
            ],
        )

        self.cameras = {
            row["view"]: row["camera"].copy() for row in self.manifest["clips"]
        }
        assets = self.folder / "Variants"
        assets.mkdir()
        self.plan = assets / "plan.json"
        shots = []
        for clip in self.manifest["clips"][::3]:
            arc = dict(
                positions_m=[[0] * 3] * 322
                + (np.array(clip["centers_m"]) - fit.REST).tolist()
            )
            (assets / (clip["id"] + "-flight.json")).write_text(json.dumps(arc))
            rooms = {room: dict(wall_ms=26.2 / 0.24) for room in ("Home", "Bay")}
            shots.append(dict(id=clip["id"], club=clip["club"], indoor=rooms))
        self.plan.write_text(
            json.dumps(
                dict(
                    scene=self.manifest["scene"],
                    shots=shots,
                    files=omni_eval.fingerprint(assets, list(assets.iterdir())),
                )
            )
        )
        self.manifest["expansion_sha256"] = flight_study.digest(self.plan)

    def load(self, renders):
        # Use an explicitly trusted synthetic test plan only in these tests.
        with patch.object(
            omni_eval, "EXPANSION_PLAN", self.manifest["expansion_sha256"]
        ):
            return fit.load_renders(renders, self.plan, self.cameras)

    def test_local_self_consistent_plan_is_not_an_approved_capture(self):
        with self.assertRaisesRegex(ValueError, "hash mismatch"):
            fit.load_renders(self.render(), self.plan, self.cameras)

    def test_wrong_plan_or_replaced_trajectory_fails(self):
        with self.assertRaisesRegex(ValueError, "complete RTX"):
            self.load(self.render(expansion_sha256="e" * 64))
        (self.plan.parent / "iron_a-flight.json").write_text("{}")
        with self.assertRaisesRegex(ValueError, "motion assets"):
            self.load(self.render())

    def render(self, **changes):
        path = self.folder / "complete.json"
        path.write_text(json.dumps(dict(self.manifest, **changes)))
        return [(self.folder, flight_study.digest(path))]

    def test_three_cameras_and_four_variations_share_one_training_family(self):
        clips = self.load(self.render())
        rows, audit = fit.inventory(clips, self.field)
        self.assertEqual(audit["hashed_assets"], 12)
        self.assertEqual(audit["families"], 2)
        self.assertFalse(any(r["dataset"] in {"sensor", "patch"} for r in rows))
        self.assertEqual(
            {r["family_id"] for r in rows if r["dataset"] == "rtx-expansion"},
            {omni_eval.RELEASE},
        )
        self.assertFalse(any(r["dataset"] == "divot" for r in rows))
        self.assertEqual([r for r in rows if r["modality"] == "phone"], [self.phone])
        with self.assertRaisesRegex(ValueError, "missing Behind"):
            fit.inventory(clips[:-1], self.field)
        self.field.write_text(json.dumps(dict(self.phone, family_id=omni_eval.RELEASE)))
        with self.assertRaisesRegex(ValueError, "shared family_id"):
            fit.inventory(clips, self.field)
        self.field.write_text(json.dumps(dict(self.phone, split="train")))
        with self.assertRaisesRegex(ValueError, "field development"):
            fit.inventory(clips, self.field)

    def test_require_capture_receipt_and_independent_fingerprint(self):
        renders = self.render()
        self.render(probe=True)
        with self.assertRaisesRegex(ValueError, "hash mismatch"):
            self.load(renders)
        for changes in (
            dict(probe=True),
            dict(scene={}),
            dict(shutter_samples=1),
            dict(clock_hz=30),
            dict(readout_s=0.0001),
            dict(exposure_s=0.1),
            dict(renderer="viewport"),
        ):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                self.load(self.render(**changes))
        with self.assertRaisesRegex(ValueError, "all venues"):
            self.load(self.render(clips=self.manifest["clips"][:-3]))
        self.manifest["clips"][0]["centers_m"][4][0] += 0.1
        with self.assertRaisesRegex(ValueError, "disagree"):
            self.load(self.render())

    def test_reject_substituted_camera_and_wrong_barrier_timing(self):
        clip = self.manifest["clips"][-1]
        clip["camera"]["focal"] += 1.0
        with self.assertRaisesRegex(ValueError, "camera differs"):
            self.load(self.render())
        clip["camera"] = self.cameras[clip["view"]]
        clip["first_contact_tick"] += 0.3
        with self.assertRaisesRegex(ValueError, "contact disagrees"):
            self.load(self.render())

    def test_reject_guide_paths_substitution_and_wrong_contact(self):
        sample = self.manifest["clips"][0]
        for changes in (
            dict(file="../Review.mp4"),
            dict(guide=True),
            dict(club="PW"),
            dict(id="original"),
            dict(first_contact_tick=0),
        ):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                fit._validate(dict(sample, **changes))

    def test_verify_bytes_and_native_array_before_fitting(self):
        sample = self.manifest["clips"][0]
        path = self.folder / sample["file"]
        small = np.zeros((27, 3, 4), np.uint8)
        for extras, message in (({"overlay": small}, "single luma"), ({}, "native")):
            np.savez_compressed(path, frames=small, **extras)
            sample["sha256"] = flight_study.digest(path)
            with self.assertRaisesRegex(ValueError, message):
                fit._frames(self.folder, sample)
        path.write_bytes(b"substitution")
        with self.assertRaisesRegex(ValueError, "hash mismatch"):
            fit._frames(self.folder, sample)
        path.unlink()
        path.symlink_to(self.field)
        with self.assertRaisesRegex(ValueError, "indirect"):
            fit._frames(self.folder, sample)

    def test_require_consecutive_native_exposures_without_holds(self):
        clip = self.manifest["clips"][0]
        path = self.folder / clip["file"]
        pixels = np.broadcast_to(
            np.arange(27, dtype=np.uint8)[:, None, None], (27, 540, 960)
        ).copy()
        np.savez_compressed(path, frames=pixels)
        clip["sha256"] = flight_study.digest(path)
        np.testing.assert_array_equal(fit._frames(self.folder, clip), pixels)
        pixels[15] = pixels[14]
        np.savez_compressed(path, frames=pixels)
        clip["sha256"] = flight_study.digest(path)
        with self.assertRaisesRegex(ValueError, "Repeated frame"):
            fit._frames(self.folder, clip)

    def test_exclude_partial_contact_and_post_rebound(self):
        sample = dict(self.manifest["clips"][-3], first_contact_tick=2.11)
        pixels = fit.project(sample["camera"], sample["centers_m"])
        offers = [(t, *pixels[t + 2], [t]) for t in (1, 2, 3)]
        offers += [(1, 20, 20, 8, [-i]) for i in range(1, 26)]
        with patch.object(fit.detector, "candidates", return_value=(offers, "mixed")):
            arm, data = fit.examples(sample, None)
            self.assertEqual((arm, data), fit.examples(sample, None))
        self.assertEqual(arm, "mixed")
        self.assertEqual([a for a, b in data if b is not None], [[1]])
        self.assertEqual(sum(b is None for _, b in data), 4)
