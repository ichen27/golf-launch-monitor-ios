"""Independent panels, missing observations, paired images and blind input."""

import json
import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision.indoor_replay import replay
from vision.indoor_samples import generate
from vision.indoor_score import summarize
from vision.indoor_study import audit, load, paired, path_for
from vision.indoor_target import ARMS, candidates, caps, predict, prior


class DataTests(unittest.TestCase):
    def test_pair_validation(self):
        row = dict(view="lead", event_id="1", center=[20, 40], arm="simple")
        other = dict(row, arm="indoor")
        paired([row, other])
        for second in [
            row,
            dict(other, center=None),
            dict(other, view="behind"),
            dict(other, arm="other"),
        ]:
            with self.assertRaises(ValueError):
                paired([row, second])

    def test_path_cannot_escape(self):
        with self.assertRaises(ValueError):
            path_for(Path(), {"stem": "../example"})

    @unittest.skipUnless(find_spec("cv2"), "Optional renderer")
    def test_source_binding_and_blind_labels(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bays = root / "bays"
            generate(bays, 2, 2)
            for name in (
                "RUN.md",
                "phone.jsonl",
                "train-phone.json",
                "blind-phone.json",
                "movies.json",
            ):
                (root / name).touch()
            a = load(bays / "train.json")
            b = load(bays / "blind.json")
            (root / "phone.jsonl").write_text(
                json.dumps(
                    dict(
                        dataset="foo",
                        version="v1",
                        session_id="one",
                        day="2026-01-01",
                        event_id="p",
                        family_id="p",
                        split="train",
                        modality="phone",
                        view="behind",
                        asset_sha256="1" * 64,
                    )
                )
            )
            (root / "frames").mkdir()
            np.save(root / "frames" / "empty.npy", np.zeros((80, 80, 3), np.uint8))
            a.append(
                dict(stem="empty", arm="real", event_id="p", view="behind", center=None)
            )
            self.assertEqual(audit(root, a, b)["split"]["rows"], 19)
            with self.assertRaisesRegex(ValueError, "Unexpected"):
                audit(root, a, [dict(b[0], center=None)] + b[1:])
            path_for(root, b[0]).write_bytes(b"edited")
            with self.assertRaisesRegex(ValueError, "Unmatched"):
                audit(root, a, b)


class TargetTests(unittest.TestCase):
    @unittest.skipUnless(find_spec("cv2"), "Optional image stack")
    def test_cap_ignores_club_covering_bottom(self):
        y, x = np.mgrid[:140, :200]
        image = np.full((140, 200, 3), 100, np.uint8)
        image[(x - 110) ** 2 + (y - 94) ** 2 <= 9**2] = 248
        image[96:104, 90:121] = 22
        peaks = caps(image, "trail")
        self.assertLess(np.linalg.norm(peaks[:, :2] - [110, 94], axis=1).min(), 1.5)
        points, feat = candidates(image, "behind")
        self.assertLess(np.linalg.norm(points[:, :2] - [110, 94], axis=1).min(), 1.5)
        self.assertEqual(len(points), len(feat))
        self.assertTrue(np.isfinite(feat).all())

    def test_empty_and_invalid_image(self):
        with self.assertRaises(ValueError):
            candidates(np.zeros((10, 80, 3), np.uint8), "behind")
        with patch(
            "vision.indoor_target.candidates", return_value=(np.empty((0, 3)), None)
        ):
            self.assertEqual(predict(None, "lead", {"real": []}), {"real": None})

    def test_appearance_can_outweigh_preference(self):
        spots = np.array([[130, 80, 5], [50, 80, 5]])
        im = np.zeros((140, 260, 3), np.uint8)
        bias = prior(spots, im.shape, "trail")
        self.assertGreater(bias[0], bias[1])

        class Model:
            def __init__(self, a, b):
                self.p = np.array([[1 - a, a], [1 - b, b]])

            def predict_proba(self, unused):
                return self.p

        with patch("vision.indoor_target.candidates", return_value=(spots, None)):
            model = {"real": [Model(0.2, 0.8), Model(0.2, 0.9), Model(1, 0.1)]}
            p = predict(im, "trail", model)["real"]
            self.assertEqual(p["point"], [50, 80])
            self.assertEqual(p["score"], 0.8)


class ComparisonTests(unittest.TestCase):
    def test_occlusion_without_motion_abstains(self):
        frames = np.full((43, 100, 100), 70, np.uint8)
        frames[:16, 42:53, 42:53] = 229
        targets = dict.fromkeys(ARMS, dict(point=[47, 47], score=0.99))
        out = replay(iter(frames), "trail", targets)
        self.assertIsNone(out["indoor"]["frame"])
        self.assertEqual(out["loss_only"]["frame"], 76)

    def test_no_read_and_wrong_target_stay_in_denominator(self):
        refs = {
            "1": dict(panel="a", status="strike", center=[20, 30], bracket=[10, 11]),
            "2": dict(panel="a", status="no_departure", center=[20, 30]),
            "3": dict(panel="b", status="static", center=None),
            "4": dict(panel="a", status="unavailable", address_unknown=True),
        }
        point = dict(point=[20, 30], score=0.75)
        selected = {k: dict.fromkeys(ARMS, None) for k in refs}
        selected["1"].update(real=dict(point, point=[60, 80]), indoor=point)
        selected["3"]["simple"] = point
        observed = {
            k: {a: dict(frame=None, path=[]) for a in (*ARMS, "loss_only")}
            for k in ("1", "2", "4")
        }
        for a in ["real", "indoor"]:
            observed["1"][a] = dict(
                frame=12, path=[[12, 22, 10], [13, 24, 7], [14, 26, 5]]
            )
        observed["2"]["loss_only"]["frame"] = 10
        report = summarize(refs, selected, observed)
        self.assertEqual(report["a"]["real"]["joint"], 0)
        self.assertEqual(report["a"]["indoor"]["joint"], 1)
        self.assertEqual(report["a"]["indoor"]["present"], 2)
        self.assertEqual(report["a"]["simple"]["address"], {"miss": 2, "unknown": 1})
        self.assertEqual(report["b"]["simple"]["address"], {"false": 1})
        self.assertEqual(
            report["a"]["change_to_indoor"]["loss_only"]["alarms"]["loss"], 1
        )
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            summarize(refs, selected, {})
        observed["1"]["indoor"]["path"] = []
        with self.assertRaisesRegex(ValueError, "Unsupported"):
            summarize(refs, selected, observed)


if __name__ == "__main__":
    unittest.main()
