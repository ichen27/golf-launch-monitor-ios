"""Trail plate provenance, ball selection, mobile video timing and matched scoring."""

import json
import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision.indoor_study import save
from vision.trail_room import sample
from vision.trail_room_score import evaluate, sealed, summarize
from vision.trail_study import fit, on_movie, verify
from vision.trail_target import consensus, extract, locate
from vision.transfer_study import digest


class StudyTests(unittest.TestCase):
    def test_smoke_fit_both_passes(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for folder in ["base", "aug"]:
                dest = root / folder
                dest.mkdir()
                path = dest / "a.npy"
                np.save(path, np.ones(3) * len(folder))
                sha = digest(path)
                src = dict(
                    modality="rendered",
                    view="trail",
                    event_id=folder,
                    family_id=folder,
                    asset_sha256=sha,
                    split="train",
                    seed=len(folder),
                    version="v1",
                    dataset="room-plates",
                )
                (dest / "inventory.jsonl").write_text(json.dumps(src) + "\n")
                save(
                    dest / "train.json",
                    [
                        dict(
                            event_id=folder,
                            view="trail",
                            arm="room",
                            path=str(path),
                            source=sha,
                            sha256=sha,
                            center=None,
                        )
                    ],
                )
            save(root / "base/movies.json", [])
            with (
                patch("vision.trail_study.examples", return_value=([], np.zeros(0))),
                patch("vision.trail_study.train", return_value={}) as train,
            ):
                _, stats = fit(root)
                self.assertEqual(len(train.call_args.args[0]["room"]), 2)
                self.assertEqual(stats["counts"]["room"]["frames"], 2)
                path.write_bytes(b"changed")
                with self.assertRaisesRegex(ValueError, "Changed training"):
                    fit(root)

    def test_calibration_movies_never_fit(self):
        src = dict(
            modality="phone",
            event_id="h",
            view="trail",
            split="train",
            dataset="range-setup",
            asset_sha256="1" * 64,
        )
        item = dict(
            event_id="h",
            view="trail",
            stem="one",
            arm="real",
            source="1" * 64,
            sha256="1" * 64,
        )
        with self.assertRaisesRegex(ValueError, "Invalid training"):
            verify([src], [item], [item])

    def test_path_and_loss_use_absolute_frames(self):
        path = dict(
            reason="outgoing_path",
            frame=120,
            path=[[120, 1, 2], [121, 8, 9], [122, 16, 16]],
        )
        with (
            patch("vision.trail_study.digest", return_value="h"),
            patch("vision.trail_study.stream", return_value=iter([np.zeros(1)] * 160)),
            patch(
                "vision.trail_study.locate", return_value={"room": {"point": [4, 5]}}
            ),
            patch("vision.trail_study.track", return_value={"room": path}),
        ):
            result = on_movie(dict(path="fake.mov", sha256="h"), {})
            self.assertEqual(result["motion"]["room"]["frame"], 180)
            self.assertEqual(result["motion"]["room"]["path"][-1], [182, 16, 16])

    def test_changed_predictions_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            save(root / "p.json", {})
            save(root / "lock.json", {"p.json": digest(root / "p.json")})
            self.assertEqual(sealed(root, "p.json"), {})
            (root / "p.json").write_text("[]")
            with self.assertRaises(ValueError):
                sealed(root, "p.json")

    def test_joint_requires_both_conditions(self):
        ref = dict(center=[20, 20], bracket=[100, 101], status="strike")
        p = dict(point=[23, 20])
        trace = dict(frame=103, path=[[i, i, i] for i in range(103, 106)])
        hit = evaluate(ref, p, trace)
        wrong = evaluate(ref, {"point": [24, 20]}, trace)
        late = evaluate(ref, p, dict(trace, frame=104))
        self.assertTrue(hit["joint"])
        self.assertFalse(late["joint"])
        self.assertFalse(wrong["joint"])
        with self.assertRaises(ValueError):
            evaluate(ref, p, dict(trace, path=[]))
        quiet = evaluate(
            dict(ref, center=None, status="no_departure"),
            None,
            dict(frame=None, path=[]),
        )
        alarm = evaluate(dict(ref, center=None, status="no_departure"), p, trace)
        output = summarize(
            [
                dict(status="strike", previous=late, base=wrong, room=hit),
                dict(status="no_departure", previous=quiet, base=quiet, room=alarm),
            ]
        )
        self.assertEqual(output["base_to_room"], dict(gain=1, loss=0))
        self.assertEqual(output["room"]["alarms"], 1)
        self.assertEqual(output["room"]["false"], 1)
        self.assertEqual(output["room"]["visible"], 1)


class SelectionTests(unittest.TestCase):
    def test_consensus_no_multiple_votes_from_one_frame(self):
        glare = np.tile([430, 350, 7, 0.81], (15, 1))
        ball = [510, 360, 7, 0.72]
        top = consensus([np.vstack([glare, ball]), np.array([ball]), np.array([ball])])
        self.assertEqual(top["point"], [510, 360])
        self.assertEqual(top["votes"], 3)
        self.assertIsNone(consensus([np.empty((0, 4))] * 3))
        with self.assertRaises(ValueError):
            locate([], {})

    @unittest.skipUnless(find_spec("cv2"), "OpenCV optional")
    def test_reproducible_orange_under_iron(self):
        plate = np.full((540, 960, 3), 135, np.uint8)
        meta = dict(diameter_px=17, view="trail", center=[505, 400])
        rgb, labels = sample(plate, meta, 16500128)
        self.assertTrue(labels["iron"])
        self.assertEqual(labels["cover"], "orange")
        self.assertTrue(np.array_equal(rgb, sample(plate, meta, 16500128)[0]))
        self.assertTrue((plate == 135).all())
        proposals, _ = extract(rgb, "trail")
        self.assertLess(
            np.linalg.norm(proposals[:, :2] - labels["center"], axis=1).min(), 3
        )
        with self.assertRaises(ValueError):
            sample(plate, dict(meta, center=[1, 1]), 1)
