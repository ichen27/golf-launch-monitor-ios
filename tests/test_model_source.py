"""Reject old and mixed simulator inputs before using or distributing weights."""

import hashlib
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

import numpy as np

from vision import (
    expansion_fit,
    lead_club,
    lead_temporal,
    lead_temporal_score,
    model_source,
    native_detector,
    native_detector_eval,
    native_detector_pack,
    native_detector_sweep,
    native_fast,
    omni_eval,
)


class CameraSourceTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name).resolve()
        self.model = self.root / "network.json"

    def weights(self, schema):
        self.model.write_text(json.dumps(dict(schema=schema)))
        return hashlib.sha256(self.model.read_bytes()).hexdigest()

    def test_only_the_matching_checked_native_file_can_be_used(self):
        path = self.root / "flight-detector-receipt.json"
        receipt = dict(
            **model_source.provenance([omni_eval.EXPANSION_PLAN, omni_eval.SWEEP_PLAN]),
            schema=model_source.NATIVE,
            detector=self.weights(model_source.NATIVE),
            manifests=["a" * 64],
            bridge="b" * 64,
            trainer="c" * 64,
            components=25,
            matched=2,
            sweep_components=10,
        )
        with self.assertRaisesRegex(ValueError, "Missing coupled-only"):
            model_source.verify_model(self.model)
        path.write_text(json.dumps(receipt))
        self.assertEqual(
            model_source.verify_model(self.model, model_source.NATIVE), receipt
        )
        with self.assertRaises(ValueError):
            model_source.verify_model(self.model, model_source.LEAD)
        for mutation in (
            dict(optical_seeds=[1, 10]),
            dict(augmentation_components=1),
            dict(scene={"release": omni_eval.RELEASE}),
            dict(
                scene=dict(
                    receipt["scene"], components=dict(omni_eval.PINNED, Home="a" * 64)
                )
            ),
            dict(plans=[omni_eval.EXPANSION_PLAN]),
            dict(manifests=["old"]),
            dict(trainer=None),
            dict(bridge="not-a-hash"),
            dict(components=0),
            dict(sweep_components=-1),
            dict(matched=26),
            dict(detector="e" * 64),
            dict(training_source="mixed"),
        ):
            with self.subTest(changed=list(mutation)):
                path.write_text(json.dumps(dict(receipt, **mutation)))
                with self.assertRaises(ValueError):
                    model_source.verify_model(self.model)
        path.write_text(json.dumps(receipt))
        self.model.write_text(
            json.dumps(dict(schema=model_source.NATIVE, changed=True))
        )
        with patch("subprocess.Popen") as worker:
            with (
                self.assertRaises(ValueError),
                native_detector.bridge(self.root, self.model),
            ):
                pass
            worker.assert_not_called()

    def test_lead_file_and_training_audit_must_agree_on_reviewed_plans(self):
        path = self.root / "fit.json"
        plans = sorted(omni_eval.BAG_OFFSETS)
        receipt = dict(
            **model_source.provenance(plans),
            model=self.weights(model_source.LEAD),
            detector="e" * 64,
            training_rows=14,
            development_rows=4,
            audit=dict(plans=plans, render_sha256="a" * 64),
        )
        path.write_text(json.dumps(receipt))
        self.assertEqual(
            model_source.verify_model(self.model, model_source.LEAD), receipt
        )
        for mutation in (
            dict(plans=plans[:1]),
            dict(training_rows=0),
            dict(development_rows=None),
            dict(detector="old"),
            dict(plans=["a" * 64], audit=dict(receipt["audit"], plans=["a" * 64])),
            dict(audit=dict(plans=plans)),
            dict(scene=None),
        ):
            with self.subTest(changed=list(mutation)):
                path.write_text(json.dumps(dict(receipt, **mutation)))
                with self.assertRaises(ValueError):
                    model_source.verify_model(self.model)

    def test_native_manifest_and_pack_reject_unapproved_plan_even_with_valid_scene(
        self,
    ):
        path = self.root / "complete.json"
        path.write_text(
            json.dumps(
                dict(
                    schema="dimple-rtx-expansion-v1",
                    scene=model_source.provenance([])["scene"],
                    renderer="PathTracing",
                    clock_hz=240,
                    probe=False,
                    expansion_sha256=omni_eval.SWEEP_PLAN,
                )
            )
        )
        with self.assertRaisesRegex(ValueError, "verified RTX"):
            native_detector.manifest(
                self.root, hashlib.sha256(path.read_bytes()).hexdigest()
            )
        with (
            patch.dict(sys.modules, cv2=Mock()),
            self.assertRaisesRegex(ValueError, "native training"),
        ):
            native_detector_pack.pack(path, self.root / "rows.npz")
        self.assertFalse((self.root / "rows.npz").exists())

    def test_legacy_club_predictions_cannot_be_relabeled_as_current(self):
        frozen = self.root / "predictions.json"
        frozen.write_text(json.dumps([dict(id="one")]))
        audit = dict(plans=[omni_eval.SWEEP_PLAN], render_sha256="a" * 64)
        clips = [("one", None, {"stationary": True})]
        receipt = dict(
            **model_source.provenance(audit["plans"]),
            audit=audit,
            baseline=False,
            predictions=hashlib.sha256(frozen.read_bytes()).hexdigest(),
        )
        with patch.object(
            lead_club, "training_inventory", return_value=(clips, [], audit)
        ):
            path = self.root / "freeze.json"
            path.write_text(json.dumps(receipt))
            self.assertEqual(lead_club.simulation(self.root, frozen)["attempts"], 0)
            for mutation in (
                dict(predictions="e" * 64),
                dict(baseline=True),
                dict(scene={}),
                dict(audit={}),
            ):
                path.write_text(json.dumps(dict(receipt, **mutation)))
                with self.assertRaisesRegex(ValueError, "checked coupled Lead"):
                    lead_club.simulation(self.root, frozen)

    def test_baseline_flag_cannot_bypass_temporal_inventory_binding(self):
        self.weights(model_source.LEAD)
        with self.assertRaisesRegex(ValueError, "schema"):
            lead_temporal_score.run(
                None, None, self.model, None, None, "dev", baseline=True
            )

    def test_lead_warm_cache_refuses_old_or_renamed_features(self):
        path = self.root / ("c" * 64 + ".npz")
        arrays = dict(x=np.zeros((1, 103)), y=np.zeros((1, 6)), coverage=np.zeros(4))
        np.savez(path, **arrays, key=path.stem)
        x, y, coverage = lead_temporal.checked_cache(path)
        self.assertEqual((x.shape, y.shape, coverage.shape), ((1, 103), (1, 6), (4,)))
        for old in ({}, {"key": "f" * 64}):
            np.savez(path, **arrays, **old)
            with self.assertRaisesRegex(ValueError, "deprecated"):
                lead_temporal.checked_cache(path)

    def test_deprecated_model_commands_stop_before_loading_artifacts(self):
        from vision import paired_native

        for run, count in (
            (native_detector_eval.synthetic, 1),
            (native_detector_sweep.select, 2),
            (expansion_fit.run, 6),
            (native_fast.augmentation, 1),
            (native_fast.train, 6),
            (paired_native.load, 2),
            (paired_native.main, 0),
        ):
            with (
                self.subTest(command=run),
                self.assertRaisesRegex(ValueError, "(?i)deprecated"),
            ):
                run(*[None] * count)


if __name__ == "__main__":
    unittest.main()
