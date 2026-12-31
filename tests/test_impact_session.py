"""The targets and marker windows below are synthetic, not field measurements."""

import csv
import hashlib
import io
import json
import os
import runpy
import subprocess
import unittest
from contextlib import redirect_stderr, redirect_stdout
from copy import deepcopy
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import numpy as np
from scipy.spatial.transform import Rotation

from vision.equipment_study import assign, registry
from vision.impact_measurement import measure
from vision.impact_session import audit, compare, main, make_plan, template

observation = runpy.run_path(
    str(Path(__file__).with_name("test_impact_measurement.py"))
)["observation"]
SETUP = dict(id="test", club="7 Iron", headId="h", shaftId="s", ballId="b")
LIBRARY = json.dumps({"setups": [SETUP]}).encode()
DAY = "2026-12-01"


def schedule(day=DAY, seed=10, pilot=None, library=LIBRARY):
    return make_plan(library, "test", day, seed, [30, 39], 10, pilot)


def capture(plan, slot=1, angle=0, ball_speed=58):
    data = template(plan)
    data.update(date=plan["date"], setupId="test", faceCenterM=[0.014, 0.002, 0])
    frame = Rotation.from_rotvec([0, 0, angle]).as_matrix()
    data["attempts"][slot - 1].update(
        source=1,
        row=slot,
        centerFromLocal=np.eye(3).tolist(),
        record=observation(frame, ball_speed),
    )
    return data


def plan_args(lib, dest, setup_id="test"):
    return [
        "plan",
        setup_id,
        DAY,
        str(lib),
        str(dest),
        "--seed",
        "10",
        "--approach-mps",
        "30",
        "39",
        "--offset-mm",
        "10",
    ]


def example_library(arc):
    bridge = Path(__file__).resolve().parents[1] / "vision" / "material_replay.mjs"
    script = """
        const {loadEngine} = await import(process.argv[1])
        const {exampleSetups} = await loadEngine(process.argv[2])
        console.log(JSON.stringify({setups:exampleSetups}))
    """
    return json.loads(
        subprocess.check_output(
            ["node", "--input-type=module", "-e", script, bridge.as_uri(), arc],
            timeout=15,
        )
    )


class SessionTests(unittest.TestCase):
    def test_schedule_has_randomized_complete_blocks_and_signed_offsets(self):
        p = schedule()
        self.assertEqual(p, schedule())
        slots = p["slots"]
        self.assertNotEqual(slots, schedule(seed=11)["slots"])
        self.assertEqual([s["slot"] for s in slots], list(range(1, 41)))
        offsets = {
            "center": (0, 0),
            "toe": (10, 0),
            "heel": (-10, 0),
            "high": (0, 10),
            "low": (0, -10),
        }
        for block in range(1, 5):
            group = [s for s in slots if s["block"] == block]
            self.assertEqual(
                {(s["site"], s["approachMps"]) for s in group},
                {(site, speed) for site in offsets for speed in (30, 39)},
            )
        for s in slots:
            self.assertEqual((s["toeMm"], s["upMm"]), offsets[s["site"]])

    def test_invalid_plan(self):
        for args in [
            ("unknown", DAY, 5, [20, 30], 10),
            ("test", "2026-02-30", 5, [20, 30], 10),
            ("test", DAY, -1, [20, 30], 10),
            ("test", DAY, 5, [0, 1], 10),
            ("test", DAY, 5, [1, 1], 10),
            ("test", DAY, 5, [1, 2], float("nan")),
        ]:
            with self.subTest(args=args), self.assertRaises(ValueError):
                make_plan(LIBRARY, *args)

    def test_round_trip_frames_and_partial_measurements(self):
        plan = schedule()
        c = capture(plan)
        first = c["attempts"][0]
        basis = Rotation.from_rotvec([0.05, 0.1, 0.2]).as_matrix()
        first["centerFromLocal"] = basis.tolist()
        report, rows = audit(LIBRARY, plan, c)
        self.assertEqual(
            (
                report["planned"],
                report["incoming"],
                report["mapped"],
                report["measured"],
            ),
            (40, 1, 1, 1),
        )
        self.assertEqual(len(report["conditions"]), 10)
        self.assertEqual(rows[0][:3], (1, 1, "test"))
        np.testing.assert_allclose(rows[0][3:], basis @ [2, -20, 12], atol=1e-7)
        actual = report["attempts"][0]["measurement"]
        np.testing.assert_allclose(
            actual["postHeadOmegaRadS"], basis @ [4, -75, 98], atol=1e-7
        )
        np.testing.assert_allclose(
            actual["strikeMm"],
            1000 * (basis @ [0.014, 0.012, 0.006] - c["faceCenterM"])[1:],
        )
        self.assertAlmostEqual(
            actual["normalRestitution"], measure(first["record"])["normalRestitution"]
        )
        self.assertEqual(report["attempts"][1]["preError"], "Missing capture")
        only = next(g for g in report["conditions"] if g["measured"])
        self.assertIsNone(only["translationFraction"]["sampleSD"])
        self.assertEqual(
            only["ballEnergyFraction"], dict(n=0, mean=None, sampleSD=None)
        )

    def test_mirrored_axes_change_axial_and_polar_signs_differently(self):
        p = schedule()
        c = capture(p)
        c["attempts"][0]["centerFromLocal"] = np.diag([1, -1, 1]).tolist()
        result, rows = audit(LIBRARY, p, c)
        np.testing.assert_allclose(rows[0][3:], [-2, -20, -12], atol=1e-7)
        m = result["attempts"][0]["measurement"]
        np.testing.assert_allclose(m["postHeadOmegaRadS"], [-4, -75, -98], atol=1e-7)
        np.testing.assert_allclose(m["strikeMm"], [-14, 6])
        self.assertAlmostEqual(
            m["normalRestitution"], measure(observation())["normalRestitution"]
        )

    def test_outcomes_cannot_select_or_alter_input_rows(self):
        p = schedule()
        baseline, rows = audit(LIBRARY, p, capture(p))
        self.assertEqual(baseline["measured"], 1)
        c = capture(p, ball_speed=80)
        report, changed = audit(LIBRARY, p, c)
        self.assertEqual(rows, changed)
        group = next(g for g in report["conditions"] if g["measured"])
        self.assertEqual(group["outsidePassiveRange"], 1)
        self.assertGreater(group["normalRestitution"]["mean"], 1)
        r = c["attempts"][0]["record"]
        del r["before"]["ballM"], r["after"]
        r.update(headOmegaRadS=[1, 1, 1], smash=1.4, ballOmegaRadS=[100, 0, 0])
        pre, unchanged = audit(LIBRARY, p, c)
        self.assertEqual(rows, unchanged)
        self.assertIn("measurementError", pre["attempts"][0])
        self.assertEqual(pre["measured"], 0)

    def test_group_spread_is_by_planned_condition_with_explicit_denominators(self):
        p = schedule()
        slots = [
            s["slot"]
            for s in p["slots"]
            if s["site"] == "toe" and s["approachMps"] == 30
        ]
        c = capture(p, slots[0], ball_speed=57)
        c["attempts"] = [
            c["attempts"][slots[0] - 1],
            capture(p, slots[1], 0.1)["attempts"][slots[1] - 1],
        ]
        second = c["attempts"][1]
        second.update(source=None, row=None)
        second["record"].update(ballInertiaKgM2=8.3e-6, ballOmegaRadS=[0, -500, 0])
        report, rows = audit(LIBRARY, p, c)
        self.assertEqual(len(report["attempts"]), 40)
        self.assertEqual((report["incoming"], len(rows)), (2, 1))
        group = next(g for g in report["conditions"] if g["measured"])
        self.assertEqual(
            (group["planned"], group["measured"], group["ballEnergyFraction"]["n"]),
            (4, 2, 1),
        )
        values = [measure(a["record"])["normalRestitution"] for a in c["attempts"]]
        self.assertAlmostEqual(group["normalRestitution"]["mean"], sum(values) / 2)
        self.assertAlmostEqual(
            group["normalRestitution"]["sampleSD"], abs(values[0] - values[1]) / 2**0.5
        )
        np.testing.assert_allclose(group["strikeMm"]["mean"], [10, 6])

    def test_pre_issues_localized_to_each_slot(self):
        p = schedule()
        c = capture(p, 5)
        for slot, basis in enumerate(
            [
                None,
                np.diag([1, 0, 1]).tolist(),
                np.eye(2).tolist(),
                (2 * np.eye(3)).tolist(),
            ],
            1,
        ):
            entry = capture(p, slot)["attempts"][slot - 1]
            entry["centerFromLocal"] = basis
            c["attempts"][slot - 1] = entry
        report, rows = audit(LIBRARY, p, c)
        for a in report["attempts"][:4]:
            self.assertIn("preError", a)
        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0][1], 5)

    def test_lock_schedule_source_rows_and_prevent_reuse(self):
        p = schedule()
        c = capture(p)
        for changes in [
            dict(planSha256="other"),
            dict(date="2026-12-02"),
            dict(setupId="other"),
        ]:
            with (
                self.subTest(changes=changes),
                self.assertRaisesRegex(ValueError, "disagree"),
            ):
                audit(LIBRARY, p, dict(c, **changes))
        for changes in [
            dict(slot=1),
            dict(slot=False),
            dict(source=1, row=1),
            dict(row=1),
            dict(source=0, row=2),
        ]:
            invalid = deepcopy(c)
            invalid["attempts"][1].update(**changes)
            with (
                self.subTest(changes=changes),
                self.assertRaisesRegex(ValueError, "unique"),
            ):
                audit(LIBRARY, p, invalid)
        c["attempts"][1] = capture(p, 2, ball_speed=55)["attempts"][1]
        with self.assertRaisesRegex(ValueError, "Reused"):
            audit(LIBRARY, p, c)
        p["slots"].reverse()
        with self.assertRaisesRegex(ValueError, "changed"):
            audit(LIBRARY, p, c)

    def test_follow_up_rejects_changed_library_reused_shots_and_pilot_or_earlier_dates(
        self,
    ):
        p = schedule()
        c = capture(p)
        pilot, _ = audit(LIBRARY, p, c)
        for day, seed in [(DAY, 11), ("2025-12-01", 11), ("2026-12-02", 10)]:
            with self.assertRaisesRegex(ValueError, "later"):
                schedule(day, seed, pilot)
        with self.assertRaisesRegex(ValueError, "assembly"):
            schedule("2026-12-02", 11, pilot, LIBRARY.replace(b'"b"', b'"new"'))
        # Refit only before freezing a second date, retaining physical IDs.
        lib = LIBRARY + b"\n"
        future = schedule("2026-12-02", 11, pilot, lib)
        fresh = capture(future, angle=0.01)
        report, _ = audit(lib, future, fresh, pilot)
        self.assertEqual(report["measured"], 1)
        with self.assertRaisesRegex(ValueError, "Reused"):
            audit(lib, future, capture(future), pilot)
        with self.assertRaisesRegex(ValueError, "changed"):
            audit(LIBRARY, future, fresh, pilot)
        with self.assertRaisesRegex(ValueError, "changed"):
            audit(lib, future, fresh)
        with self.assertRaisesRegex(ValueError, "changed"):
            audit(lib, future, fresh, dict(pilot, measured=2))
        with self.assertRaisesRegex(ValueError, "pilot"):
            schedule("2026-12-03", 12, report)

    def test_cli_blocks_missing_checkout_and_ambiguous_inputs_before_writing(self):
        with TemporaryDirectory() as folder, patch.dict(os.environ):
            os.environ.pop("ARC_MATERIAL_CHECKOUT", None)
            root = Path(folder)
            lib = root / "equipment.json"
            dest = root / "pilot"
            for data, opts, error in [
                (LIBRARY, [], "Supply --arc"),
                (LIBRARY, ["--arc", str(root)], "Equipment preflight failed"),
                (
                    b'{"setups":[],"setups":[]}',
                    ["--arc", str(root)],
                    "Duplicate equipment library key",
                ),
            ]:
                lib.write_bytes(data)
                stderr = io.StringIO()
                with (
                    self.subTest(error=error),
                    redirect_stderr(stderr),
                    self.assertRaises(SystemExit),
                ):
                    main(plan_args(lib, dest) + opts)
                self.assertIn(error, stderr.getvalue())
                self.assertFalse(dest.exists())

    @unittest.skipUnless(
        os.environ.get("ARC_MATERIAL_CHECKOUT"), "Requires the pinned engine"
    )
    def test_cli_preflights_even_unused_assemblies_in_pinned_engine(self):
        example = example_library(os.environ["ARC_MATERIAL_CHECKOUT"])
        chosen = example["setups"][0]["id"]
        with TemporaryDirectory() as folder:
            root = Path(folder)
            lib = root / "equipment.json"
            dest = root / "pilot"
            invalid = deepcopy(example)
            invalid["setups"][1]["ball"]["radiusM"] = -0.02
            for data, selected in [
                (LIBRARY, "test"),
                (json.dumps(invalid).encode(), chosen),
            ]:
                lib.write_bytes(data)
                stderr = io.StringIO()
                with (
                    self.subTest(selected=selected),
                    redirect_stderr(stderr),
                    self.assertRaises(SystemExit),
                ):
                    main(plan_args(lib, dest, selected))
                self.assertIn("Equipment preflight failed", stderr.getvalue())
                self.assertFalse(dest.exists())
            lib.write_text(json.dumps(example))
            main(plan_args(lib, dest, chosen))
            plan = json.loads((dest / "plan.json").read_text())
            self.assertEqual(
                plan["librarySha256"], hashlib.sha256(lib.read_bytes()).hexdigest()
            )
            self.assertEqual(plan["protocol"]["equipment"]["id"], chosen)

    def test_cli_writes_non_overwriting_paired_maps_ready_for_the_router(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            lib = root / "equipment.json"
            lib.write_bytes(LIBRARY)
            d = root / "pilot"
            out = root / "result"
            args = plan_args(lib, d) + ["--arc", str(root)]
            # The routing fixture has identifiers only. Exercise the real
            # physical checks in the engine-backed CLI test separately.
            with patch("vision.impact_session._preflight") as preflight:
                main(args)
                preflight.assert_called_once_with(root, LIBRARY)
                with redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                    main(args)
            with (d / "schedule.csv").open() as f:
                self.assertEqual(len(list(csv.DictReader(f))), 40)
            p = d / "plan.json"
            c = d / "capture.json"
            self.assertEqual(
                json.loads(c.read_text()), template(json.loads(p.read_text()))
            )
            c.write_text(json.dumps(capture(json.loads(p.read_text()), 7)))
            with redirect_stdout(io.StringIO()):
                main(["audit", str(p), str(c), str(lib), str(out)])
            self.assertEqual(
                json.loads((out / "audit.json").read_text())["measured"], 1
            )
            rows = [dict(source=1, row=k, delivery=dict(club="7 Iron")) for k in (7, 8)]
            setups = registry(json.loads(LIBRARY))
            control, _ = assign(rows, setups, out / "control.csv")
            with_rate, _ = assign(rows, setups, out / "rotation.csv")
            self.assertNotIn("headOmegaRadS", control[0]["delivery"])
            self.assertEqual(control[1], with_rate[1])
            self.assertEqual(control[1]["reason"], "no_setup_assignment")
            np.testing.assert_allclose(
                with_rate[0]["delivery"]["headOmegaRadS"], [2, -20, 12], atol=1e-7
            )


class CompareTests(unittest.TestCase):
    """Small synthetic files with the TrackMan review schema."""

    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.session = Path(tmp.name)
        self.control = self.session / "control"
        self.rotation = self.session / "rotation"
        p = schedule()
        c = capture(p)
        c["attempts"][1] = capture(p, 2, 0.02)["attempts"][1]
        self.audit, rows = audit(LIBRARY, p, c)
        (self.session / "audit.json").write_text(json.dumps(self.audit))
        for folder in (self.control, self.rotation):
            folder.mkdir()
            on = folder == self.rotation
            mapping = self.session / (folder.name + ".csv")
            with mapping.open("w", newline="") as f:
                csv.writer(f).writerows(r if on else r[:3] for r in rows)
            review = dict(
                profile=dict(
                    sha256=p["librarySha256"],
                    setup_map_sha256=hashlib.sha256(mapping.read_bytes()).hexdigest(),
                ),
                base="coupled-7i-1",
                face_frame="strike",
                equipment={"test": SETUP},
                engine_sha256=p["engineSha256"],
            )
            (folder / "Review.json").write_text(json.dumps(review))
            contacts = {}
            table = []
            for source, row, setup, *rates in rows:
                failed = on and row == 2
                normal, toe, up = rates if on else [None] * 3
                table.append(
                    dict(
                        shot=row,
                        source=source,
                        row=row,
                        club="7 Iron",
                        setup_id=setup,
                        club_status="out_of_bounds" if failed else "available",
                        face_frame="strike",
                        pre_normal_rad_s=normal,
                        pre_toe_rad_s=toe,
                        pre_up_rad_s=up,
                        delivery_speed_mph=89,
                        delivery_offset_mm=9,
                        delivery_height_mm=8,
                        tm_forward_m=100,
                        tm_right_m=0,
                        club_forward_m=100,
                        club_right_m=0.9144 if on else 1.8288,
                        club_speed_mph=100,
                    )
                )
                if failed:
                    continue
                shaft = dict(
                    initialRadS=rates if on else [0, 0, 0],
                    headRadS=[5, -76, 100] if on else [0, -79, 104],
                )
                transfer = dict(
                    approachMps=40,
                    separationMps=32,
                    headIncidentJ=200,
                    ballTranslationJ=80,
                    ballToHeadRatio=0.43,
                )
                event = dict(
                    kind="club",
                    outgoing=[44.704, 0, 0],
                    targetOmega=[111, 222, 333],
                    contactStudy=dict(shaft=shaft, transfer=transfer),
                )
                contacts[str(row)] = dict(event=event, setupId=setup)
            (folder / "ClubContact.json").write_text(json.dumps(contacts))
            with (folder / "Replay.csv").open("w", newline="") as f:
                writer = csv.DictWriter(f, fieldnames=table[0])
                writer.writeheader()
                writer.writerows(reversed(table) if on else table)

    def test_reject_extra_range_settings_outside_the_frozen_plan(self):
        for folder in (self.control, self.rotation):
            path = folder / "Review.json"
            raw = path.read_bytes()
            for key, value in (
                ("impact_response_version", "impact-response-v1"),
                ("impact_response_sha256", "a" * 64),
                ("range_air_version", "normalized-range-air-v1"),
                ("range_air_sha256", "a" * 64),
                ("club_corrections", {"map_sha256": ["a" * 64]}),
            ):
                review = json.loads(raw)
                section = review if key == "club_corrections" else review["profile"]
                section[key] = value
                path.write_text(json.dumps(review))
                with (
                    self.subTest(arm=folder.name, field=key),
                    self.assertRaisesRegex(ValueError, "does not pin"),
                ):
                    compare(self.session, self.control, self.rotation)
                path.write_bytes(raw)

    def test_paired_landing_and_measured_errors_share_the_eligible_rows(self):
        out = self.session / "paired"
        main(
            [
                "compare",
                str(self.session),
                str(self.control),
                str(self.rotation),
                str(out),
            ]
        )
        scored = json.loads((out / "paired.json").read_text())
        self.assertEqual(
            (scored["planned"], scored["mapped"], scored["paired"]), (40, 2, 1)
        )
        self.assertEqual(scored["rows"][1]["rotationStatus"], "out_of_bounds")
        metrics = scored["metrics"]
        self.assertEqual(metrics["landingYd"], dict(n=1, controlMAE=2, rotationMAE=1))
        self.assertNotIn("ballEnergyFraction", metrics)
        self.assertAlmostEqual(
            metrics["ballSpeedMph"]["controlMAE"],
            abs(100 - np.hypot(58, 0.6) / 0.44704),
        )
        np.testing.assert_allclose(scored["rows"][0]["trackmanMinusSurveyMm"], [-1, 2])
        m = self.audit["attempts"][0]["measurement"]
        self.assertAlmostEqual(
            metrics["translationFraction"]["rotationMAE"],
            abs(0.4 - m["translationFraction"]),
        )
        self.assertAlmostEqual(
            metrics["normalRestitution"]["rotationMAE"],
            abs(0.8 - m["normalRestitution"]),
        )
        np.testing.assert_allclose(
            metrics["postHeadOmegaRadS"]["rotationMAE"], [1, 1, 2], atol=1e-7
        )
        np.testing.assert_allclose(
            metrics["postHeadOmegaRadS"]["controlMAE"], [4, 4, 6], atol=1e-7
        )

    def test_changed_pin_units_profile_assembly_shot_or_flight_fails(self):
        for path, old, new in [
            ("Review.json", self.audit["plan"]["engineSha256"], "other"),
            ("Review.json", self.audit["plan"]["librarySha256"], "other"),
            ("Review.json", '"shaftId": "s"', '"shaftId": "x"'),
            ("Replay.csv", ",89,", ",90,"),
            ("Replay.csv", ",100,0,", ",101,0,"),
            ("ClubContact.json", '"1":', '"3":'),
            ("ClubContact.json", "44.704", "100"),
            ("ClubContact.json", '"setupId": "test"', '"setupId": "wrong"'),
        ]:
            target = self.rotation / path
            original = target.read_bytes()
            self.assertIn(old.encode(), original)
            target.write_bytes(original.replace(old.encode(), new.encode()))
            with (
                self.subTest(path=path, old=old),
                self.assertRaises((ValueError, KeyError)),
            ):
                compare(self.session, self.control, self.rotation)
            target.write_bytes(original)
        (self.session / "rotation.csv").write_text("changed")
        with self.assertRaisesRegex(ValueError, "map"):
            compare(self.session, self.control, self.rotation)


@unittest.skipUnless(
    os.environ.get("ARC_MATERIAL_CHECKOUT")
    and os.environ.get("COUPLED_SCENES")
    and find_spec("pxr"),
    "Requires pinned engine, coupled scenes and OpenUSD",
)
class ReplayIntegrationTests(unittest.TestCase):
    def test_real_engine_contacts_pair_with_synthetic_measurements(self):
        from vision.trackman_replay import bake

        arc = os.environ["ARC_MATERIAL_CHECKOUT"]
        example = runpy.run_path(
            str(Path(__file__).with_name("test_equipment_study.py"))
        )["record"]
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            profile = root / "equipment.json"
            library = example_library(arc)
            profile.write_text(json.dumps(library))
            assembly = library["setups"][0]["id"]
            pilot = root / "pilot"
            main(plan_args(profile, pilot, assembly) + ["--arc", arc])
            plan_path = pilot / "plan.json"
            capture_path = pilot / "capture.json"
            c = capture(json.loads(plan_path.read_text()))
            c["setupId"] = assembly
            capture_path.write_text(json.dumps(c))
            session = root / "session"
            with redirect_stdout(io.StringIO()):
                main(
                    [
                        "audit",
                        str(plan_path),
                        str(capture_path),
                        str(profile),
                        str(session),
                    ]
                )
            for mode in ("control", "rotation"):
                bake(
                    os.environ["COUPLED_SCENES"],
                    arc,
                    root / mode,
                    [example()],
                    profile,
                    session / (mode + ".csv"),
                )
            result = compare(session, root / "control", root / "rotation")
            self.assertEqual(result["paired"], 1)
            self.assertEqual(result["metrics"]["normalRestitution"]["n"], 1)
            details = json.loads((root / "rotation" / "ClubContact.json").read_text())[
                "1"
            ]["event"]["contactStudy"]
            np.testing.assert_allclose(
                result["rows"][0]["rotation"]["postHeadOmegaRadS"],
                np.array(details["shaft"]["headRadS"]) - [4, -75, 98],
                atol=1e-7,
            )
