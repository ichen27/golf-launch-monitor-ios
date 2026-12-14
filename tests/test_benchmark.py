import io
import json
import tempfile
import unittest
from collections import Counter
from hashlib import sha256
from pathlib import Path

import numpy as np

from vision.benchmark_pack import save, unpack
from vision.benchmark_plan import BLOCKS, COUNTS, plan
from vision.benchmark_run import INDEX, inputs
from vision.benchmark_score import compare, passed, score, summary, unique, validate
from vision.shot_matrix import sample


class BenchmarkTests(unittest.TestCase):
    def test_assignment(self):
        seeds = set()
        for split, n in BLOCKS.items():
            trials = plan(split, "example")
            self.assertEqual(trials, plan(split, "example"))
            self.assertEqual(len(trials), 400 * n)
            self.assertEqual(
                Counter(t.foam_grams for t in trials if t.group == "foam"),
                dict.fromkeys([4, 7, 9, 13], 15 * n),
            )
            for t in trials:
                self.assertNotIn(t.seed, seeds)
                self.assertGreaterEqual(t.seed, 8_000_000)
                seeds.add(t.seed)
                self.assertTrue(7 <= t.lead <= 11)
                self.assertTrue(0 < t.exposure <= 1 / 240)
                self.assertEqual(t.kind == "whiff", t.group == "control")
            for g, count in COUNTS.items():
                for inside in (True, False):
                    cell = [t for t in trials if t.group == g and t.inside == inside]
                    self.assertEqual(len(cell), count * n // 2)
                    if g == "core":
                        self.assertEqual(
                            set(Counter(t.stratum for t in cell).values()), {20 * n}
                        )
        self.assertNotEqual(plan("test", "a"), plan("test", "b"))

    def test_lock_counts_and_development_example(self):
        for split, n in BLOCKS.items():
            lock = json.loads((INDEX / f"{split}-lock.json").read_text())
            self.assertEqual(lock["count"], n * 400)
            for g, count in COUNTS.items():
                self.assertEqual(
                    lock["coverage"][g]["environment"],
                    dict.fromkeys(["indoor", "outdoor"], count * n // 2),
                )
        from vision.benchmark_run import locked

        lock = json.loads((INDEX / "dev-lock.json").read_text())
        answers = locked(INDEX / "dev-answers.json", lock["answers_sha256"])
        predictions = validate(
            json.loads((INDEX / "dev-example.json").read_text()),
            answers,
            lock["inputs_sha256"],
        )
        result = score(answers, predictions)
        self.assertEqual(
            result, json.loads((INDEX / "dev-scores.json").read_text())["scores"]
        )

    def test_inference_boundary(self):
        t = next(t for t in plan("dev", "example") if t.foam_grams == 7)
        info = sample(t.club, t.kind, t.seed, True, foam_grams=7)
        info.update(
            inside=t.inside,
            cm=t.cm,
            angle=t.angle,
            color=t.color,
            exposure=t.exposure,
            start=-t.lead,
            empirical=False,
            crop=[0, 0, 960, 540],
            camera=dict(
                eye=[-2, 0, 1],
                aim=[0, 0, 0],
                width=960,
                height=540,
                focal=840,
                k1=0,
                readout=0,
                seed=t.seed,
            ),
            light="day",
        )
        with tempfile.TemporaryDirectory() as directory:
            d = Path(directory)
            path = d / "raw.npz"

            def render():
                np.savez(
                    path,
                    info=json.dumps(info),
                    images=np.arange(20, dtype=np.uint8),
                    sizes=np.ones(20, dtype=int),
                    truth=np.arange(100).reshape((20, 5)),
                )

            render()
            data, setup, answer = unpack(path, t)
            self.assertEqual(answer["grams"], 7)
            self.assertNotIn("seed", setup["camera"])
            self.assertEqual(
                set(setup),
                {
                    "camera",
                    "tee_m",
                    "grams",
                    "diameter_mm",
                    "exposure_s",
                    "fps",
                    "frames",
                    "sha256",
                },
            )
            with np.load(io.BytesIO(data)) as raw:
                self.assertEqual(set(raw.files), {"images", "sizes"})
            info["private_plate"] = True
            render()
            with self.assertRaises(ValueError):
                unpack(path, t)
            path.unlink()
            uid = sha256(data).hexdigest()[:24]
            clip = d / (uid + ".npz")
            clip.write_bytes(data)
            digest = save(d / "dev-inputs.json", {uid: setup})
            lock = dict(count=1, inputs_sha256=digest, split="dev")
            self.assertEqual(list(inputs(d, lock)), [(uid, setup, clip)])
            clip.write_bytes(b"changed")
            with self.assertRaises(ValueError):
                list(inputs(d, lock))

    def test_complete_predictions_only(self):
        with self.assertRaises(ValueError):
            json.loads('{"id":null,"id":null}', object_pairs_hook=unique)
        for pred in (
            {},
            {"id": None, "extra": None},
            {"id": [True, 0, 0]},
            {"id": [1, 2]},
            {"id": [float("nan"), 1, 1]},
        ):
            with self.assertRaises(ValueError):
                validate(dict(inputs_sha256="a", predictions=pred), {"id": {}}, "a")
        with self.assertRaises(ValueError):
            validate(
                dict(inputs_sha256="wrong", predictions={"id": None}), {"id": {}}, "a"
            )

    def test_simultaneous_limits_and_misses(self):
        r = dict(
            group="core",
            stratum="driver",
            environment="indoor",
            reference=[100, 12, -5],
        )
        rows = {"a": r, "b": r, "c": r}
        self.assertTrue(passed(r, [103, 10.5, -3.5]))
        for p in ([103.001, 12, -5], [100, 13.501, -5], [100, 12, -6.501], None):
            self.assertFalse(passed(r, p))
        pred = dict(a=[100, 12, -5], b=None, c=[106, 12, -5])
        result = summary(rows, pred)
        self.assertEqual(
            (result["passed"], result["inaccurate_reads"], result["no_reads"]),
            (1, 1, 1),
        )
        self.assertEqual(result["mae"][0], 3)
        self.assertEqual(compare(rows, pred, pred)["paired95"], [0, 0])
        base = dict.fromkeys(rows)
        self.assertEqual(compare(rows, pred, base)["gains"], 1)
        self.assertEqual(summary(rows, base)["mae"], None)
        whiffs = {k: dict(group="control", reference=None) for k in rows}
        self.assertEqual(summary(whiffs, pred)["false_launches"], 2)
