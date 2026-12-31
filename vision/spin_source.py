"""Validate the real-only spin prior and its private export receipt without ML dependencies."""

from __future__ import annotations

import hashlib
import json
import math
import re
from datetime import date
from pathlib import Path

SOURCE = "trackman-real-only-v1"
VERSION = 2
RECEIPT = "spin-receipt.json"


def _finite(v):
    return type(v) in (float, int) and math.isfinite(v)


def _check(model):
    if (
        not isinstance(model, dict)
        or set(model) != {"version", "training_source", "lower", "upper", "trees"}
        or type(model["version"]) is not int
        or model["version"] != VERSION
        or model["training_source"] != SOURCE
    ):
        raise ValueError("Expected a v2 real-only spin prior without an optical ranker")
    for bounds in (model["lower"], model["upper"]):
        if (
            not isinstance(bounds, list)
            or len(bounds) != 3
            or not all(map(_finite, bounds))
        ):
            raise ValueError("Invalid spin prior bounds")
    if any(lo > hi for lo, hi in zip(model["lower"], model["upper"])):
        raise ValueError("Invalid spin prior bounds")
    if not isinstance(model["trees"], list) or len(model["trees"]) != 120:
        raise ValueError("Expected 120 prior trees")
    for tree in model["trees"]:
        if not isinstance(tree, list) or not tree:
            raise ValueError("Expected a nonempty prior tree")
        seen = {0}
        for i, node in enumerate(tree):
            if (
                i not in seen
                or not isinstance(node, dict)
                or set(node)
                != {"feature", "left", "right", "threshold", "back", "side"}
                or not all(_finite(node[k]) for k in ("threshold", "back", "side"))
                or not all(type(node[k]) is int for k in ("feature", "left", "right"))
            ):
                raise ValueError("invalid prior tree node")
            f, left, right = node["feature"], node["left"], node["right"]
            if f == -2 and left == right == -1:
                continue
            if not (
                0 <= f < 3
                and i < left < right < len(tree)
                and left not in seen
                and right not in seen
            ):
                raise ValueError("invalid prior tree edges")
            seen.update((left, right))


def verify_spin(path: str | Path) -> dict:
    """Call before staging a trusted private export. Never ship the receipt."""
    path = Path(path)
    try:
        raw = path.read_bytes()
        model = json.loads(raw)
        _check(model)
        receipt = json.loads((path.parent / RECEIPT).read_bytes())
        if not isinstance(receipt, dict) or set(receipt) != {
            "training_source",
            "sha256",
            "records_sha256",
            "train_counts",
            "holdout",
            "holdout_rows",
        }:
            raise ValueError("Invalid spin receipt")
        counts = receipt["train_counts"]
        holdout = date.fromisoformat(receipt["holdout"])
        if (
            receipt["training_source"] != SOURCE
            or receipt["sha256"] != hashlib.sha256(raw).hexdigest()
            or not re.fullmatch("[0-9a-f]{64}", receipt["records_sha256"])
            or type(receipt["holdout_rows"]) is not int
            or receipt["holdout_rows"] <= 0
            or not isinstance(counts, dict)
            or len(counts) < 2
            or any(
                type(n) is not int or n <= 0 or date.fromisoformat(d) >= holdout
                for d, n in counts.items()
            )
        ):
            raise ValueError("Invalid real-only spin receipt or model digest")
        return model
    except (OSError, TypeError, OverflowError, RecursionError) as e:
        raise ValueError("Missing or invalid real-only spin model or receipt") from e
