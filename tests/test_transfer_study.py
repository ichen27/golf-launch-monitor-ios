"""Tests for the screen, source isolation, timing and paired denominators."""

import json
import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path
from unittest.mock import Mock, patch

import numpy as np

from vision import transfer_score, transfer_study
from vision.transfer_departure import freeze, onset, times
from vision.transfer_detector import SEEDS, detect, examples, score
from vision.transfer_detector import _learn_archived as learn
from vision.transfer_score import compare, summarize, timing, upright
from vision.transfer_study import ARMS, frame, infer, paired_check


def point(x, y, probability=0.9):
    return dict(point=[x, y], score=probability)


class DetectorTest(unittest.TestCase):
    def test_no_read_location_and_empty_controls(self):
        self.assertEqual(score(None, [5, 5]), ("miss", None))
        self.assertEqual(score(None, None), ("quiet", None))
        self.assertEqual(score(point(4, 4), None), ("false", None))
        self.assertEqual(score(point(3, 4, 0.5), [6, 4]), ("hit", 3))
        self.assertEqual(score(point(3, 4), [6, 5])[0], "wrong")
        self.assertEqual(score(point(3, 4, 0.49), [3, 4])[0], "miss")

    @unittest.skipUnless(find_spec("cv2"), "Optional image stack")
    def test_dark_and_bright_controls(self):
        a = np.zeros((100, 160, 3), np.uint8)
        self.assertEqual(detect(a, {"zero": None}), {"zero": None})
        y, x = np.mgrid[:100, :160]
        a[(y - 40) ** 2 + (x - 50) ** 2 < 36] = 250
        a[(y - 70) ** 2 + (x - 130) ** 2 < 36] = 120
        feat, target = examples(a, [50, 40])
        self.assertEqual(sum(target), 1)
        self.assertEqual(len(feat), len(target))
        self.assertGreater(len(target), 1)
        self.assertEqual(sum(examples(a, None)[1]), 0)

    def test_class_weight_and_seed(self):
        x = np.array([[0], [0], [0], [1]], np.float32)
        data = [(x, np.array([0, 0, 0, 1]))]
        with self.assertRaises(ValueError):
            learn([(0.8, data)], 41)
        with self.assertRaises(ValueError):
            learn([(1, [(x, np.zeros(4, dtype=int))])], 41)
        with patch("sklearn.ensemble.ExtraTreesClassifier") as model:
            learn([(0.6, data), (0.4, data)], 41)
            weights = model.return_value.fit.call_args.kwargs["sample_weight"]
            np.testing.assert_allclose(weights, [0.15] * 4 + [0.10] * 4)
            self.assertEqual(model.call_args.kwargs["random_state"], 41)

    def test_equal_geometry_required(self):
        r = dict(
            stem="a_raw",
            mode="raw",
            group=1,
            domain="paired",
            view="behind",
            center=[1, 2],
        )
        s = dict(r, mode="finished", stem="a_finished")
        self.assertEqual(paired_check([r, s]), {"a_raw", "a_finished"})
        for example in [
            [r],
            [r, r, s],
            [r, dict(s, center=[2, 1])],
            [r, dict(s, view="lead")],
        ]:
            with self.assertRaises(ValueError):
                paired_check(example)

    def test_no_labels_at_inference_and_correct_crop_origin(self):
        r = dict(stem="img", domain="replay", view="behind", group=1, mode="real")
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            np.save(folder / "img.npy", np.zeros((96, 60, 3), np.uint8))
            self.assertEqual(frame(folder, r)[0].shape, (48, 60, 3))
            self.assertEqual(frame(folder, dict(r, view="trail"))[1], 0)
            with self.assertRaises(ValueError):
                frame(folder, dict(r, stem="../bad"))
            with self.assertRaises(ValueError):
                infer(folder, [dict(r, center=[1, 2])], {})
            outputs = {
                f"{a}-{seed}": point(i, 7, confidence)
                for a in ARMS
                for i, (seed, confidence) in enumerate(zip(SEEDS, [0.9, 0.2, 0.58]))
            }
            with patch("vision.transfer_study.detect", return_value=outputs):
                p = infer(folder, [r], {})
            self.assertEqual(p["img"]["phone"], point(2, 55, 0.58))


class StudyTest(unittest.TestCase):
    def test_end_to_end_frozen_scoring(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            study = root / "study"
            movies = root / "departure"
            study.mkdir()
            movies.mkdir()

            def save(name, data):
                (root / name).write_text(json.dumps(data))

            row = dict(
                stem="trail-001", group="1", view="trail", mode="real", domain="replay"
            )
            for filename in ["RUN.md", "inventory.jsonl", "blind.json"]:
                save(filename, [])
            save("study/blind.json", [row])
            save("departure/sensitivity-roster.json", [row])
            save(
                "study/train.json",
                [
                    dict(row, stem="test_" + k, mode=k, domain="paired", center=[3, 4])
                    for k in ("raw", "finished")
                ],
            )
            for i, path in enumerate(
                [
                    "study/test_raw",
                    "study/test_finished",
                    "study/trail-001",
                    "departure/trail-001",
                ]
            ):
                np.save(root / path, np.full((60, 60, 3), i, np.uint8))
            predictions = {
                f"{arm}-{seed}": point(14, 15) for arm in ARMS for seed in SEEDS
            }
            with (
                patch.dict("sys.modules", cv2=Mock()),
                patch("vision.transfer_study.read_rows"),
                patch("vision.transfer_study.check", return_value={}),
                patch("vision.transfer_study.train", return_value={}),
                patch("vision.transfer_study.detect", return_value=predictions),
            ):
                transfer_study.run(
                    study, root / "models", root / "inventory.jsonl", movies
                )
            save("departure/timed.json", {"trail-001": dict.fromkeys(ARMS, 52)})
            freeze(root)
            key = root / "key.json"
            save(
                "key.json",
                {
                    "trail-001": dict(
                        panel="trail",
                        center=[14, 15],
                        status="strike",
                        bracket=[51, 52],
                    )
                },
            )
            transfer_score.run(root, key, root / "scores.json")
            scores = json.loads((root / "scores.json").read_text())
            self.assertEqual(scores["trail"]["phone"]["timing"], dict(on_time=1))
            self.assertEqual(scores["trail_200_strikes"]["raw"]["address"], dict(hit=1))
            save("departure/timed.json", {})
            with self.assertRaisesRegex(ValueError, "changed"):
                transfer_score.run(root, key, root / "second.json")


class TimingTest(unittest.TestCase):
    def test_reappearance_and_unusable_contrast(self):
        self.assertIsNone(onset([200] * 35 + [30] * 8 + [200] * 38, [80] * 40))
        self.assertIsNone(onset([85] * 30 + [5] * 30, [80] * 40))
        self.assertEqual(onset([200] * 30 + [12] * 14, [50] * 40), 30)

    def test_absolute_movie_index_and_missing_address(self):
        frames = np.full((65, 60, 80), 35, np.uint8)
        frames[:34, 24:37, 24:37] = 210
        p = dict(phone=point(30, 30), raw=point(30, 30), finished=None)
        self.assertEqual(times(frames, p, 380), dict(phone=414, raw=414, finished=None))

    def test_timing_bracket(self):
        ref = dict(status="strike", bracket=[380, 382])
        self.assertEqual(
            [timing(ref, i) for i in [377, 378, 384, 385, None]],
            ["early", "on_time", "on_time", "late", "no_time"],
        )
        self.assertEqual(timing(dict(status="no_departure"), 1), "alarm")
        self.assertEqual(timing(dict(status="ambiguous"), 1), "unscored")


class PairedTest(unittest.TestCase):
    def test_transforms(self):
        self.assertEqual(upright("behind", 0.5, 0.5), [539, 0])
        self.assertEqual(upright("trail", 1918.5, 1078.5), [959, 539])
        self.assertEqual(upright("lead", 2, 4), [2, 4])

    def test_wins_and_losses(self):
        self.assertEqual(
            compare([False, True, False], [True, False, True]),
            dict(gain=2, loss=1, delta_pp=33.33, paired_p=1.0),
        )
        self.assertIsNone(compare([], [])["delta_pp"])

    def test_no_dropping_invisible_or_unreturned_shots(self):
        refs = {
            "one": dict(
                panel="trail", center=[10, 10], status="strike", bracket=[4, 5]
            ),
            "two": dict(panel="trail", center=[10, 10], status="no_departure"),
            "three": dict(panel="trail", center=None, status="static"),
        }
        p = {
            k: {s: None for a in ARMS for s in [a] + [f"{a}-{i}" for i in SEEDS]}
            for k in refs
        }
        t = {k: dict.fromkeys(ARMS) for k in ("one", "two")}
        p["two"]["raw"] = point(10, 10)
        p["three"]["finished"] = point(21, 32)
        t["two"]["raw"] = 12
        s = summarize(refs, p, t)["trail"]
        self.assertEqual(s["phone"]["present"], 2)
        self.assertEqual(s["phone"]["timing"], dict(no_time=1, quiet=1))
        self.assertEqual(s["raw"]["timing"], dict(no_time=1, alarm=1))
        self.assertEqual(s["finished"]["address"], dict(miss=2, false=1))
        self.assertEqual(s["raw"]["vs_phone"]["delta_pp"], 50)
        with self.assertRaises(ValueError):
            summarize(refs, p, {})


if __name__ == "__main__":
    unittest.main()
