"""Shared staging and evaluation check for the private native camera models.

The transfer manifest digests are recorded at capture. Model receipts record
which checked renders produced a particular file, independent of its filename.
Use only artifacts obtained from a trusted private source.
"""

import hashlib
import json
import re
from pathlib import Path

from . import omni_eval

NATIVE = "dimple-flight-detector-1"
LEAD = "dimple-lead-temporal-1"
SOURCE = "coupled-rtx-only-v1"


def provenance(plans):
    """Record the plans verified during ingestion, including secondary inputs."""
    return dict(
        training_source=SOURCE,
        scene=dict(
            release=omni_eval.RELEASE,
            rig=omni_eval.RIG_ID,
            components=dict(omni_eval.PINNED),
        ),
        plans=sorted(set(plans)),
    )


def _sha(value):
    return isinstance(value, str) and bool(re.fullmatch("[0-9a-f]{64}", value))


def _positive(value):
    return type(value) is int and value > 0


def _verify_native(receipt):
    count = receipt.get("components")
    matched = receipt.get("matched")
    sweep = receipt.get("sweep_components")
    manifests = receipt.get("manifests")
    plans = [omni_eval.EXPANSION_PLAN]
    if sweep:
        plans.append(omni_eval.SWEEP_PLAN)
    if (
        receipt.get("schema") != NATIVE
        or not _sha(receipt.get("trainer"))
        or not _sha(receipt.get("bridge"))
        or not isinstance(manifests, list)
        or not manifests
        or not all(map(_sha, manifests))
        or len(manifests) != len(set(manifests))
        or not _positive(count)
        or not _positive(matched)
        or matched >= count
        or type(sweep) is not int
        or not 0 <= sweep < count
        or receipt["plans"] != sorted(plans)
    ):
        raise ValueError("Unexpected native detector training sources")


def _verify_lead(receipt):
    audit = receipt.get("audit")
    plans = receipt["plans"]
    if (
        not _sha(receipt.get("detector"))
        or not _positive(receipt.get("training_rows"))
        or not _positive(receipt.get("development_rows"))
        or not isinstance(audit, dict)
        or not _sha(audit.get("render_sha256"))
        or plans != audit.get("plans")
        or plans != sorted(set(plans))
        or not set(plans).issubset(omni_eval.BAG_OFFSETS)
    ):
        raise ValueError("Unexpected Lead training sources")


def verify_model(path, expected_schema=None):
    """Reject legacy, mixed, unbound and unrecognized model files before use."""
    path = Path(path)
    raw = path.read_bytes()
    model = json.loads(raw)
    schema = model.get("schema") if isinstance(model, dict) else None
    if schema not in (NATIVE, LEAD) or (expected_schema and schema != expected_schema):
        raise ValueError("Unexpected camera model schema")
    native = schema == NATIVE
    name = "flight-detector-receipt.json" if native else "fit.json"
    try:
        receipt = json.loads((path.parent / name).read_bytes())
    except OSError as exc:
        raise ValueError(f"Missing coupled-only camera model receipt {name}") from exc
    if not isinstance(receipt, dict):
        raise ValueError("Invalid camera model receipt")
    omni_eval.require_receipt(receipt.get("scene"))
    plans = receipt.get("plans")
    if (
        receipt.get("training_source") != SOURCE
        or receipt.get("detector" if native else "model")
        != hashlib.sha256(raw).hexdigest()
        or not isinstance(plans, list)
        or not plans
        or not all(map(_sha, plans))
        or "optical_seeds" in receipt
        or "augmentation_components" in receipt
    ):
        raise ValueError("Expected a matching coupled RTX-only model receipt")
    if native:
        _verify_native(receipt)
    else:
        _verify_lead(receipt)
    return receipt
