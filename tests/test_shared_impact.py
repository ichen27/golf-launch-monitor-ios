import importlib.util
import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from iOS.Tools.shared_schema import fingerprint, validate
from vision.shared_data import CONFIDENCE_VERSION, SEEDS, Measurements
from vision.shared_impact import CENTER, SCALE, delivery_gain, inputs, physical, predict
from vision.shared_train import _train_archived as train
from vision.shared_train import agreement, fit_network, score, summary


def zero_model(version=1):
    def layers(shape):
        return [
            dict(weights=[[0] * n for _ in range(m)], bias=[0] * m)
            for n, m in zip(shape, shape[1:])
        ]

    width = 67 if version == 2 else 57
    networks = dict(
        delivery=layers([width, 64, 48, 7]), correction=layers([width + 12, 64, 48, 2])
    )
    return dict(version=version, modelID=fingerprint(networks), **networks)


class SharedImpactTests(unittest.TestCase):
    def setUp(self):
        self.values = np.array([[145, 14, 3.8, 102, 3, 2, 2, 14, 8, 7]], dtype=float)
        self.errors = np.full_like(self.values, np.nan)
        self.tags = np.full(self.values.shape, "estimated", dtype="U12")

    def features(self, view="lead", club="Driver"):
        return inputs([view], [club], self.values, self.errors, self.tags)

    def test_missing_and_inferred_not_center_strike(self):
        self.tags[0, 8] = "inferred"
        self.errors[0, 8] = 4
        self.values[0, 8] = 18
        x, base, _ = self.features()
        self.assertEqual(x.shape, (1, 57))
        self.assertEqual(x[0, 18], 0)
        self.assertEqual(x[0, 28], -1)
        self.tags[0, 8] = "missing"
        self.values[0, 8] = np.nan
        other, other_base, _ = self.features()
        np.testing.assert_array_equal(x, other)
        np.testing.assert_array_equal(base, other_base)
        self.values[0, 8] = 0
        self.tags[0, 8] = "projected"
        seen, _, _ = self.features()
        self.assertEqual(seen[0, 18], 1)
        self.assertEqual(seen[0, 28], 0.5)
        self.assertEqual(seen[0, 38], 1)

    def test_v2_only_appends_trust_for_visible_valid_measurements(self):
        self.errors[0, 3:6] = [1.5, 0.4, 0.8]
        self.tags[0, 7:9] = ["missing", "inferred"]
        self.values[0, 9] = 99
        args = ["lead"], ["Driver"], self.values, self.errors, self.tags
        trust = [[0, 1, 0.75, np.nan, -0.1, 1.1, np.inf, 1, 1, 1]]
        x, base, valid = inputs(*args, trust)
        old, old_base, old_valid = inputs(*args)
        self.assertEqual(x.shape, (1, 67))
        np.testing.assert_array_equal(x[:, :57], old)
        np.testing.assert_array_equal(x[0, 57:], [0, 1, 0.75] + [-1] * 7)
        np.testing.assert_array_equal(base, old_base)
        np.testing.assert_array_equal(valid, old_valid)
        with self.assertRaisesRegex(ValueError, "confidence"):
            inputs(*args, [1] * 10)

    def test_trust_scales_the_applied_residual_before_both_stages(self):
        model = zero_model(2)
        validate(model)
        model["delivery"][2]["bias"] = [0.5] * 7
        self.tags[0, 8] = "inferred"
        args = ["lead"], ["Driver"], self.values, self.errors, self.tags
        trust = [[0, 0, 0, 1, 0.75, 0.5, 0, np.nan, 1, 1]]
        x, base, valid = inputs(*args, trust)
        self.assertTrue(valid[0])
        np.testing.assert_array_equal(delivery_gain(x), [[0, 0.25, 0.5, 1, 1, 1, 0]])
        # Full trust locks speed and height. Inferred lateral offset starts
        # from a zero residual coordinate and receives the entire correction.
        expected = np.array([[102, 3.5, 2.75, 3.5, 16.5, 5, 7]])
        ball = np.array([[145, 14, 3.8, 2000, 0]])
        with patch("vision.shared_impact.forward", return_value=ball) as contact:
            estimate, _, z, accepted = physical(
                model["delivery"], args[1], self.values, x, base
            )
            np.testing.assert_array_equal(contact.call_args.args[1], expected)
            np.testing.assert_array_equal(estimate, expected)
            self.assertTrue(accepted[0])
            self.assertEqual(z.shape, (1, 79))
            np.testing.assert_array_equal(z[:, :67], x)
            np.testing.assert_allclose(z[:, 67:74], (expected - CENTER[3:]) / SCALE[3:])
            np.testing.assert_array_equal(predict(model, *args, trust)[:, :7], expected)

    def test_v1_ignores_confidence_and_v2_can_run_without_it(self):
        v1, v2 = zero_model(), zero_model(2)
        args = ["lead"], ["Driver"], self.values, self.errors, self.tags
        for model in [v1, v2]:
            model["delivery"][2]["bias"] = [0.25] * 7
        with patch(
            "vision.shared_impact.forward",
            return_value=np.array([[145, 14, 3.8, 2000, 0]]),
        ):
            expected = predict(v1, *args)
            np.testing.assert_array_equal(
                predict(v1, *args, np.ones_like(self.values)), expected
            )
            np.testing.assert_array_equal(predict(v2, *args), expected)
            np.testing.assert_array_equal(
                predict(v2, *args, np.full_like(self.values, -1)), expected
            )

    @unittest.skipUnless(importlib.util.find_spec("torch"), "requires PyTorch")
    def test_full_trust_removes_target_gradient_in_delivery_training(self):
        x = np.zeros((8, 67))
        x[:, 13:20] = 1
        x[:, 60:67] = 1
        y = np.ones((8, 7))
        positive = fit_network(x, y, 1, 971)
        self.assertEqual(positive, fit_network(x, -y, 1, 971))
        x[:, 60:67] = -1
        self.assertNotEqual(fit_network(x, y, 1, 971), fit_network(x, -y, 1, 971))

    def test_confidence_recipe_keeps_quality_paired_with_the_selected_law(self):
        # Give each law a distinct measurement and matching quality. In the
        # regular simulator quality draws are deliberately shared across laws.
        def simulate(split, count, *, control=False, offset=False):
            self.assertEqual(split, "train3")
            values = np.repeat(self.values, count, axis=0)
            quality = 0.25 if control else 0.5 if offset else 1.0
            values[:, 3] = 100 + quality
            return Measurements(
                seed=SEEDS[split] + np.arange(count),
                view=np.repeat("behind", count),
                club=np.repeat("Driver", count),
                values=values,
                sigma=np.full_like(values, np.nan),
                source=np.repeat(self.tags, count, axis=0),
                truth=np.column_stack((values, np.tile([2100, 1], (count, 1)))),
                whiff=np.zeros(count, dtype=bool),
                quality=np.full_like(values, quality),
            )

        def contact(clubs, delivery):
            return np.tile([145, 14, 3.8, 2000, 0], (len(clubs), 1))

        def fit(x, y, epochs, seed):
            speed = x[:, 3] * SCALE[3] + CENTER[3]
            np.testing.assert_allclose(x[:, 60], 0.84 * (speed - 100))
            self.assertEqual(set(speed), {100.25, 100.5, 101})
            self.assertIn(x.shape[1], (67, 79))
            return zero_model(2)["delivery" if x.shape[1] == 67 else "correction"]

        with (
            patch("vision.shared_train.generate", side_effect=simulate),
            patch("vision.shared_train.fit_network", side_effect=fit),
            patch("vision.shared_impact.forward", side_effect=contact),
        ):
            model, report = train(968, 1, "confidence")
            validate(model)
            self.assertEqual(model["version"], 2)
            self.assertEqual(report["generator"], CONFIDENCE_VERSION)
            rows = simulate("train3", 4)
            results, _ = score(model, rows)
            metrics = results["behind"]["all"]
            self.assertEqual(metrics["spinBias"], {"rpm": -100, "axis": -1})
            speed = metrics["deliveryByConfidence"]["speed"]["atLeast0.75"]
            self.assertEqual((speed["available"], speed["paired"]), (4, 4))
            self.assertEqual(speed["inputMAE"], speed["modelMAE"])
            json.dumps(results, allow_nan=False)

    def test_unsupported_combinations_and_incomplete_shots(self):
        self.assertFalse(self.features("close", "PW")[2][0])
        self.assertFalse(self.features("other")[2][0])
        self.assertFalse(self.features(club="4 hybrid")[2][0])
        self.tags[:, 3:] = "inferred"
        self.assertFalse(self.features("close")[2][0])
        self.assertTrue(self.features("trail")[2][0])
        self.values[0, 2] = np.nan
        self.assertFalse(self.features("trail")[2][0])

    def test_residual_is_signed_and_invalid_contact_abstains(self):
        model = zero_model()
        model["correction"][2]["bias"] = [0.1, -0.2]
        launch = np.array([[145.0, 14.0, 3.8, 2000.0, 0]])

        def run():
            return predict(
                model, ["lead"], ["Driver"], self.values, self.errors, self.tags
            )

        with patch("vision.shared_impact.forward", return_value=launch):
            output = run()
            self.assertAlmostEqual(output[0, 7], np.hypot(2100, -200))
            self.assertLess(output[0, 8], 0)
            np.testing.assert_array_equal(output[:, :7], self.values[:, 3:])
            launch[0, 0] = 85
            self.assertTrue(np.isnan(run()).all())
            launch[:] = np.nan
            self.assertTrue(np.isnan(run()).all())

    @unittest.skipUnless(
        importlib.util.find_spec("torch")
        and shutil.which("swiftc")
        and shutil.which("node"),
        "requires training tools, Swift and Node",
    )
    def test_end_to_end_training_keeps_each_event_in_one_stage(self):
        from vision.shared_data import generate

        # Entire 44-event club blocks stay on one side of the split.
        data = generate("train2", 968)
        fit_blocks = (data.seed - data.seed.min()) // 44 % 3 != 2
        stages = []

        def fit(x, y, epochs, seed):
            stages.append((x.copy(), y.copy()))
            return zero_model()["delivery" if len(stages) == 1 else "correction"]

        with patch("vision.shared_train.fit_network", side_effect=fit):
            _, report = train(968, 1, "varied")
        self.assertEqual(report["deliveryRows"], len(stages[0][0]))
        self.assertEqual(report["correctionRows"], len(stages[1][0]))
        self.assertLessEqual(len(stages[0][0]), fit_blocks.sum())
        self.assertLessEqual(len(stages[1][0]), (~fit_blocks).sum())
        self.assertEqual(stages[0][0].shape[1], 57)
        self.assertEqual(stages[1][0].shape[1], 69)
        # Distinct normalized launch vectors are fingerprints of these noisy draws.
        seen = {tuple(row[:3]) for row in stages[0][0]}
        self.assertFalse(any(tuple(row[:3]) in seen for row in stages[1][0]))
        self.assertTrue(
            all(np.isfinite(array).all() for stage in stages for array in stage)
        )
        model, _ = train(968, 1, "varied")
        validate(model)

    def test_decoding_rejects_bad_shapes_and_invalid_fingerprints(self):
        model = zero_model()
        validate(model)
        model["correction"][0]["bias"][1] += 0.1
        with self.assertRaisesRegex(ValueError, "model ID"):
            validate(model)
        model["correction"][0]["weights"][0].pop()
        with self.assertRaisesRegex(ValueError, "layer"):
            validate(model)

    def test_agreement_pairs_by_event_and_preserves_attempts(self):
        predictions = np.array(
            [[2500.0, 179], [np.nan, np.nan], [3000.0, 5], [2600.0, -179], [5000.0, 0]]
        )
        result = agreement(
            np.array([1, 2, 2, 1, 3]),
            np.array(["behind", "trail", "behind", "trail", "trail"]),
            np.zeros(5, dtype=bool),
            predictions,
        )
        self.assertEqual(
            result["behind-trail"],
            dict(
                strikes=2,
                commonReturns=1,
                meanAbsoluteRpmGap=100,
                meanAbsoluteAxisGap=2,
            ),
        )
        self.assertIsNone(result["lead-close"]["meanAbsoluteRpmGap"])

    def test_missing_reads_preserved_and_axis_wraps(self):
        predictions = np.zeros((3, 9))
        predictions[0, -1] = -179
        predictions[1, :] = np.nan
        truth = np.zeros((3, 12))
        truth[0, -1] = 179
        result = summary(predictions, truth, np.array([False, False, True]))
        self.assertEqual(result["mae"]["axis"], 2)
        self.assertEqual(result["strikes"], 2)
        self.assertEqual(result["returns"], 1)
        self.assertEqual(result["jointPasses"], 1)
        self.assertEqual(result["whiffReturns"], 1)

    @unittest.skipUnless(shutil.which("bash"), "Build script needs Bash")
    def test_build_setting_validates_and_removes_stale_candidate(self):
        stage = Path(__file__).resolve().parents[1] / "tests/archived-stage-fixtures.sh"
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "Fixtures").mkdir()
            export = root / "SharedImpact.json"
            export.write_text(json.dumps(zero_model()))
            installed = root / "app/Experimental/SharedImpact.json"

            def stage_model(**options):
                env = dict(
                    PATH=os.environ["PATH"],
                    TARGET_BUILD_DIR=folder,
                    SRCROOT=folder,
                    UNLOCALIZED_RESOURCES_FOLDER_PATH="app",
                    **options,
                )
                return subprocess.run(
                    ["bash", str(stage)], env=env, capture_output=True, text=True
                )

            ok = stage_model(DIMPLE_SHARED_IMPACT=export)
            self.assertEqual(ok.returncode, 0, ok.stderr)
            self.assertEqual(installed.read_bytes(), export.read_bytes())
            export.write_text("{}")
            self.assertNotEqual(stage_model(DIMPLE_SHARED_IMPACT=export).returncode, 0)
            self.assertEqual(stage_model().returncode, 0)
            self.assertFalse(installed.exists())
