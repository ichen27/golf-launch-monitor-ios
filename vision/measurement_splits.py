"""Check split isolation across training and evaluation inventories before fitting."""

import argparse
import hashlib
import json
import re
from collections import Counter
from datetime import date
from pathlib import Path

BASE = {"event_id", "family_id", "dataset", "version", "split", "modality"}
OPTIONAL = {"variant", "asset_sha256"}
PHONE_IDS = ("session_id", "participant_id", "venue_id")
PAIRED_VIEWS = ("behind", "trail", "lead")
SPLITS = ("train", "dev", "test")


def _string(row, key):
    value = row.get(key)
    if not isinstance(value, str) or not value or value != value.strip():
        raise ValueError(f"missing or invalid {key}")
    return value


def _validate(row):
    if not isinstance(row, dict):
        raise ValueError("expected a JSON object")
    for key in sorted(BASE):
        _string(row, key)
    split, modality = row["split"], row["modality"]
    if split not in SPLITS or modality not in (
        "numeric",
        "rendered",
        "phone",
        "monitor",
    ):
        raise ValueError("unknown split or modality")
    allowed = BASE | OPTIONAL
    if modality in ("phone", "rendered"):
        allowed.add("view")
        if _string(row, "view") not in (*PAIRED_VIEWS, "close"):
            raise ValueError("unknown view")
    if modality in ("phone", "monitor"):
        allowed.update(("day", *PHONE_IDS))
        day = _string(row, "day")
        try:
            canonical = date.fromisoformat(day).isoformat()
        except ValueError:
            raise ValueError("invalid recording day") from None
        if canonical != day:
            raise ValueError("expected YYYY-MM-DD")
    else:
        allowed.add("seed")
        seed = row.get("seed")
        if type(seed) is not int or seed < 0:
            raise ValueError("missing or invalid seed")
        for start, reserved in ((8_000_000, "dev"), (10_000_000, "test")):
            if start <= seed < start + 1_000_000 and split != reserved:
                raise ValueError(f"reserved benchmark seed for {reserved}")
    if row.keys() - allowed:
        raise ValueError("unexpected field for this modality")
    for key in OPTIONAL.union(PHONE_IDS).intersection(row):
        _string(row, key)
    if "asset_sha256" in row and not re.fullmatch(
        r"[0-9a-fA-F]{64}", row["asset_sha256"]
    ):
        raise ValueError("invalid asset_sha256")


def _check_exposure(rows, groups, assets, require_hashes, required):
    """Reject previously disclosed attempts, including previously scored tests."""
    count = 0
    fingerprint = hashlib.sha256()
    for count, row in enumerate(rows, 1):
        try:
            _validate(row)
        except ValueError as error:
            raise ValueError(f"exposed row {count} {error}") from error
        for field in ("family_id", "event_id", "seed", "day", *sorted(required)):
            if field in row and groups.get((field, row[field])) == "test":
                raise ValueError(f"exposed row {count} shares test {field}")
        if row["modality"] in ("phone", "monitor") and required - row.keys():
            raise ValueError(f"exposed row {count} missing required recording IDs")
        digest = row.get("asset_sha256", "").lower()
        if require_hashes and not digest:
            raise ValueError(f"exposed row {count} missing asset_sha256")
        if assets.get(digest) == "test":
            raise ValueError(f"exposed row {count} shares test asset_sha256")
        fingerprint.update((json.dumps(row, sort_keys=True) + "\n").encode())
    if not count:
        raise ValueError("empty exposure history")
    return dict(exposed_rows=count, exposed_sha256=fingerprint.hexdigest())


def check(
    rows,
    *,
    holdout_session=False,
    holdout_participant=False,
    holdout_venue=False,
    require_hashes=False,
    detector_train=None,
    check_holdout=False,
    three_views=False,
    exposed=None,
):
    """Validate all sources together. Never emit individual IDs or reference values."""
    groups, event_metadata = {}, {}
    seen, assets = set(), {}
    cohort = None
    views = {}
    train_assets = set()
    counts, kinds = Counter(), Counter()
    fingerprint = hashlib.sha256()
    required = set()
    if holdout_session:
        required.add("session_id")
    if holdout_participant:
        required.add("participant_id")
    if holdout_venue:
        required.add("venue_id")
    missing, shared = set(), set()

    for index, row in enumerate(rows, 1):
        try:
            _validate(row)
        except ValueError as error:
            raise ValueError(f"row {index} {error}") from error
        split, modality = row["split"], row["modality"]
        event = row["event_id"]
        if check_holdout:
            identity = (row["dataset"], row["version"], modality)
            if cohort is None:
                cohort = identity
            elif identity != cohort:
                raise ValueError("check one dataset, version and modality per holdout")
        if three_views:
            if modality != "rendered":
                raise ValueError("--three-views expects rendered rows")
            views.setdefault((event, row.get("variant")), set()).add(row["view"])
        key = (event, modality, row.get("view"), row.get("variant"))
        if key in seen:
            raise ValueError(f"row {index} duplicate event, modality, view and variant")
        seen.add(key)
        if "asset_sha256" in row:
            digest = row["asset_sha256"].lower()
            if digest in assets:
                raise ValueError(f"row {index} duplicate asset_sha256")
            assets[digest] = split
            if split == "train" and detector_train is not None:
                train_assets.add(digest)
        elif require_hashes or (split == "train" and detector_train is not None):
            raise ValueError(f"row {index} missing asset_sha256")

        metadata = event_metadata.setdefault(event, {})
        for field in ("family_id", "day", *PHONE_IDS):
            if field in row and metadata.setdefault(field, row[field]) != row[field]:
                raise ValueError(f"row {index} inconsistent {field} within event")
        if modality in ("phone", "monitor"):
            missing.update(set(PHONE_IDS) - row.keys())
            if split == "test":
                required.update(("participant_id", "venue_id"))
        for field in ("event_id", "family_id", "seed", "day", *PHONE_IDS):
            if field not in row:
                continue
            group = (field, row[field])
            if groups.setdefault(group, split) != split:
                if field not in PHONE_IDS:
                    raise ValueError(f"row {index} shared {field} across splits")
                # A later phone test row can make this grouping mandatory.
                shared.add(field)

        counts[split] += 1
        kinds[modality] += 1
        fingerprint.update((json.dumps(row, sort_keys=True) + "\n").encode())

    if not counts:
        raise ValueError("empty manifest")
    for field in sorted(required & missing):
        raise ValueError(f"missing {field} on phone rows or monitor rows")
    for field in sorted(required & shared):
        raise ValueError(f"shared {field} across splits")
    audit = {}
    if check_holdout:
        families = Counter(
            split for (field, _), split in groups.items() if field == "family_id"
        )
        total = families.total()
        test = families["test"]
        if not families["train"]:
            raise ValueError("holdout requires training families")
        if not 5 * test <= total <= 10 * test:
            raise ValueError("test must contain 10–20% of all families")
        audit.update(
            family_splits={s: families[s] for s in SPLITS},
            test_fraction=test / total,
        )
    if three_views:
        if any(set(PAIRED_VIEWS) - present for present in views.values()):
            raise ValueError(
                "missing Behind, Trail or Lead in a rendered event variant"
            )
        audit["three_view_groups"] = len(views)
    if exposed is not None:
        if not counts["test"]:
            raise ValueError("exposure check requires a test split")
        audit.update(_check_exposure(exposed, groups, assets, require_hashes, required))
    if detector_train is not None:
        # Match the actual inputs used by detect.prepare, including supplements.
        from vision.curriculum import with_panel

        for path in with_panel(*detector_train, "train"):
            with path.open("rb") as handle:
                digest = hashlib.file_digest(handle, "sha256").hexdigest()
            if digest not in train_assets:
                raise ValueError("unlisted or duplicate detector training asset")
            train_assets.remove(digest)
        if train_assets:
            raise ValueError("declared training assets missing from detector inputs")
    return dict(
        rows=sum(counts.values()),
        events=len(event_metadata),
        families=sum(field == "family_id" for field, _ in groups),
        splits={s: counts[s] for s in SPLITS},
        modalities=dict(kinds),
        phone_holdouts=sorted(required | {"day"}) if kinds["phone"] else [],
        **(
            {"monitor_holdouts": sorted(required | {"day"})} if kinds["monitor"] else {}
        ),
        hashed_assets=len(assets),
        manifest_sha256=fingerprint.hexdigest(),
        **audit,
    )


def paired_panel(roster):
    """Reject mixed partitions and never label calibration inputs as development."""
    if not isinstance(roster, list) or len(roster) != 550:
        raise ValueError("expected the full paired roster")
    if any(not isinstance(row, dict) for row in roster):
        raise ValueError("invalid paired roster entry")
    panels = {
        (row.get("version", "spin-pilot-v1"), row.get("split", "dev")) for row in roster
    }
    if len(panels) != 1:
        raise ValueError("mixed paired panels")
    version, split = panels.pop()
    if (version, split) not in {
        ("spin-pilot-v1", "dev"),
        ("camera-accuracy-v1", "train"),
        ("camera-accuracy-v1", "test"),
    }:
        raise ValueError("unknown paired panel")
    return version, split


def paired_rows(roster, assets=None):
    version, split = paired_panel(roster)
    for index, trial in enumerate(roster):
        for view in PAIRED_VIEWS:
            row = dict(
                dataset="paired",
                version=version,
                split=split,
                modality="rendered",
                view=view,
                event_id=trial.get("id"),
                family_id=trial.get("family"),
                seed=trial.get("seed"),
            )
            if assets is not None:
                path = assets / f"{index:03d}" / f"{view.capitalize()}.npz"
                with path.open("rb") as source:
                    row["asset_sha256"] = hashlib.file_digest(
                        source, "sha256"
                    ).hexdigest()
            yield row


def _unique_fields(items):
    obj = dict(items)
    if len(obj) != len(items):
        raise ValueError("duplicate JSON field")
    return obj


def read_rows(paths, paired_roster=None, paired_assets=False):
    if paired_assets and paired_roster is None:
        raise ValueError("--paired-assets requires --paired-roster")
    for path in paths:
        with path.open() as source:
            number = 0
            for number, line in enumerate(source, 1):
                try:
                    yield json.loads(line, object_pairs_hook=_unique_fields)
                except ValueError as error:
                    raise ValueError(f"{path.name} line {number} {error}") from error
            if not number:
                raise ValueError(f"empty source {path.name}")
    if paired_roster:
        yield from paired_rows(
            json.loads(paired_roster.read_text(), object_pairs_hook=_unique_fields),
            assets=paired_roster.parent / "data" if paired_assets else None,
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifests", nargs="*", type=Path)
    parser.add_argument("--paired-roster", type=Path, help="full paired roster.json")
    parser.add_argument(
        "--paired-assets",
        action="store_true",
        help="hash each paired NPZ under data/ next to the roster",
    )
    parser.add_argument(
        "--require-hashes", action="store_true", help="require asset_sha256 on all rows"
    )
    parser.add_argument(
        "--detector-train",
        nargs=2,
        type=Path,
        metavar=("TRAIN", "COVERAGE"),
        help="require an exact match to the BallNet detector's training files",
    )
    parser.add_argument(
        "--check-holdout",
        action="store_true",
        help="require 10–20%% test families in a single dataset, version and modality",
    )
    parser.add_argument(
        "--three-views",
        action="store_true",
        help="require Behind, Trail and Lead for each rendered event and variant",
    )
    parser.add_argument(
        "--exposed",
        action="append",
        type=Path,
        metavar="JSONL",
        help="reject test overlap with previously used data (repeat for each inventory)",
    )
    for field in ("session", "participant", "venue"):
        parser.add_argument(
            f"--holdout-{field}",
            action="store_true",
            help=f"require disjoint phone {field} IDs",
        )
    args = vars(parser.parse_args())
    if args["exposed"]:
        args["exposed"] = read_rows(args["exposed"])
    rows = read_rows(
        args.pop("manifests"), args.pop("paired_roster"), args.pop("paired_assets")
    )
    try:
        print(json.dumps(check(rows, **args), indent=2))
    except (OSError, ValueError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
