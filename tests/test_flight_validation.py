import copy
import json
import math
import os
import subprocess
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from vision.flight_validation import _validate_request, compare


def example():
    shot = dict(
        engine="arc-lab/materials-v2",
        fps=240,
        positions_m=[[0, 0, 0], [0.1, 0.02, 0.04], [0.2, 0.04, 0.03], [1, 1, 1]],
        events=[
            dict(kind="club", time=0),
            dict(
                kind="ground",
                time=2.5 / 240,
                position=[0.25, 0.05, 0],
                incoming=[3, 4, -5],
                omegaIn=[0, -math.pi, 0],
            ),
            dict(kind="ground", time=3.5 / 240, position=[1, 1, 1]),
        ],
    )
    reference = dict(
        source="synthetic",
        target=dict(
            forward=0.22,
            right=0.09,
            peak=0.05,
            hang=3 / 240,
            descent=42,
            landingSpeedMps=math.sqrt(50),
            landingSpinRpm=29,
        ),
        track=dict(
            timeS=[0.5 / 240, 2.25 / 240, 2.5 / 240, 3 / 240],
            positionsM=[
                [0.05, 0.01, 0.02],
                [0.225, 0.045, 0.015],
                [0.25, 0.05, 0],
                [0.22, 0.09, 0],
            ],
        ),
    )
    return shot, reference


class FlightValidationTests(unittest.TestCase):
    def test_first_ground_is_exact_and_no_keys_are_stretched(self):
        shot, ref = example()
        before = copy.deepcopy((shot, ref))
        result = compare(shot, ref)
        self.assertEqual((shot, ref), before)
        self.assertEqual(result["mode"], "club")
        self.assertAlmostEqual(result["landing_miss_m"], 0.05)
        err = result["signed_errors"]
        self.assertAlmostEqual(err["hang"], -0.5 / 240)
        self.assertAlmostEqual(err["peak"], -0.01)
        self.assertAlmostEqual(err["descent"], 3)
        self.assertAlmostEqual(err["landingSpeedMps"], 0)
        self.assertAlmostEqual(err["landingSpinRpm"], 1)
        track = result["track"]
        self.assertEqual(track["compared"], 3)
        self.assertEqual(track["past_simulated_landing"], 1)
        self.assertAlmostEqual(track["max_distance_m"], 0)

    def test_frame_boundary_uses_event_even_when_ticks_round_up(self):
        shot, ref = example()
        shot["events"][1]["time"] = 31 / 240
        shot["positions_m"] = [[0, 0, 0]] + [[0.1, 0.02, 0.04]] * 30 + [[5, 10, 12]]
        ref["target"]["hang"] = 31 / 240
        ref["track"] = dict(timeS=[31 / 240], positionsM=[[0.25, 0.05, 0]])
        result = compare(shot, ref)
        self.assertEqual(result["track"]["mean_distance_m"], 0)
        self.assertAlmostEqual(result["signed_errors"]["peak"], -0.01)

    def test_only_measured_conditions_and_club_motion_reach_cli_solver(self):
        req = dict(
            ball="golf",
            fps=240,
            surface="fairway",
            delivery=dict(
                club="7 Iron",
                clubSpeed=81,
                dynamicLoft=25,
                attack=-4,
                path=0,
                face=0,
                side=0,
                height=0,
            ),
        )
        _validate_request(req)
        _validate_request(dict(req, air=dict(wind=[0, 1, -2], density=1.1)))
        for edits in [
            dict(launch={}),
            dict(faceFrame="unknown"),
            dict(target={}),
            dict(delivery=dict(req["delivery"], spinRate=4000)),
            dict(air=dict(density=1.2, pressureHpa=900)),
            dict(air=dict(wind=[5, 1])),
            dict(air=dict(windMph=20)),
            dict(air=dict(density=0.0)),
        ]:
            with self.subTest(edits=edits), self.assertRaises(ValueError):
                _validate_request(dict(req, **edits))

    @unittest.skipUnless(
        os.environ.get("ARC_MATERIAL_CHECKOUT"), "Requires pinned engine"
    )
    def test_wind_changes_flight_but_preserves_the_strike(self):
        from vision.material_review import _simulate

        req = dict(
            ball="golf",
            fps=240,
            surface="fairway",
            delivery=dict(
                club="7 Iron",
                clubSpeed=81,
                dynamicLoft=25,
                attack=-4,
                path=0,
                face=0,
                side=0,
                height=0,
            ),
        )
        arc = os.environ["ARC_MATERIAL_CHECKOUT"]
        calm = _simulate(arc, req)
        wind = _simulate(
            arc,
            dict(
                req,
                air=dict(
                    wind=[0, 4, 0], temperatureC=20, pressureHpa=920, humidityPct=50
                ),
            ),
        )
        self.assertEqual(calm["launch"], wind["launch"])
        self.assertEqual(calm["properties"]["air"]["density"], 1.184)
        self.assertEqual(wind["properties"]["air"]["wind"], [0, 4, 0])
        self.assertLess(wind["properties"]["air"]["density"], 1.184)
        self.assertGreater(wind["summary"]["sideM"], calm["summary"]["sideM"])

    def test_track_errors_and_no_overlap(self):
        shot, ref = example()
        ref["source"] = "independent"
        ref["track"]["positionsM"][0][2] += 0.03
        track = compare(shot, ref)["track"]
        self.assertAlmostEqual(track["mean_distance_m"], 0.01)
        self.assertAlmostEqual(track["rms_distance_m"], 0.03 / math.sqrt(3))
        self.assertAlmostEqual(track["bias_m"][2], -0.01)
        ref["track"] = dict(timeS=[3 / 240], positionsM=[[0.22, 0.09, 0]])
        self.assertEqual(
            compare(shot, ref)["track"],
            dict(observed=1, compared=0, past_simulated_landing=1),
        )

    def test_normalized_is_landmarks_only_and_launch_is_explicit(self):
        shot, ref = example()
        shot["events"].pop(0)
        ref["source"] = "normalized"
        with self.assertRaises(ValueError):
            compare(shot, ref)
        del ref["target"]["landingSpeedMps"], ref["target"]["landingSpinRpm"]
        with self.assertRaises(ValueError):
            compare(shot, ref)
        del ref["track"]
        result = compare(shot, ref)
        self.assertEqual(result["mode"], "supplied_launch")
        self.assertIsNone(result["track"])
        self.assertNotIn("landingSpinRpm", result["signed_errors"])

    def test_independent_sensor_checks_do_not_require_imputed_landmarks(self):
        shot, ref = example()
        ref["source"] = "independent"
        ref["target"] = dict(hang=3 / 240, landingSpeedMps=6.0)
        result = compare(shot, ref)
        self.assertIsNone(result["landing_miss_m"])
        self.assertEqual(set(result["signed_errors"]), {"hang", "landingSpeedMps"})
        self.assertEqual(result["track"]["compared"], 3)
        del ref["target"]["hang"]
        with self.assertRaises(ValueError):
            compare(shot, ref)
        del ref["track"]
        self.assertAlmostEqual(
            compare(shot, ref)["signed_errors"]["landingSpeedMps"], math.sqrt(50) - 6
        )

    @unittest.skipUnless(
        os.environ.get("ARC_MATERIAL_CHECKOUT"), "Requires pinned engine"
    )
    def test_cli_requires_curved_delivery_frame_before_loading_reference(self):
        from vision.material_review import _simulate
        from vision.trackman_replay import forward

        arc = os.environ["ARC_MATERIAL_CHECKOUT"]
        module = Path(__file__).resolve().parents[1] / "vision" / "material_replay.mjs"
        script = """
        const {loadEngine}=await import(process.argv[1])
        const {exampleSetups}=await loadEngine(process.argv[2])
        console.log(JSON.stringify({setups:exampleSetups}))
        """
        study = json.loads(
            subprocess.check_output(
                ["node", "--input-type=module", "-e", script, module.as_uri(), arc],
                timeout=15,
            )
        )
        req = dict(
            ball="golf",
            surface="fairway",
            fps=240,
            setupId="wide-soft",
            golfStudy=study,
            delivery=dict(
                club="Driver",
                clubSpeed=96,
                side=19,
                height=6,
                attack=2,
                path=0,
                face=2,
                dynamicLoft=17,
            ),
        )
        row = dict(
            setupId=req["setupId"],
            delivery=req["delivery"],
            launch=dict(speed=140, loft=12, direction=2, spin=2200, axis=1),
        )
        _, [(_, local)] = forward(arc, [row], dict(golfStudy=study))
        center = _simulate(arc, req)
        self.assertNotEqual(center["launch"], local["launch"])
        self.assertEqual(_simulate(arc, dict(req, faceFrame="center")), center)
        strike = _simulate(arc, dict(req, faceFrame="strike"))
        self.assertEqual(strike["launch"], local["launch"])
        self.assertEqual(strike["events"], local["events"])
        first = next(e for e in local["events"] if e["kind"] == "ground")
        with TemporaryDirectory() as folder:
            request = Path(folder) / "request.json"
            reference = Path(folder) / "reference.json"
            command = [
                sys.executable,
                "-m",
                "vision.flight_validation",
                arc,
                request,
                reference,
            ]
            request.write_text(json.dumps(req))
            failed = subprocess.run(command, capture_output=True, text=True, timeout=20)
            self.assertNotEqual(failed.returncode, 0)
            self.assertIn("curved head requires faceFrame", failed.stderr)
            request.write_text(json.dumps(dict(req, faceFrame="strike")))
            x, y, _ = first["position"]
            reference.write_text(
                json.dumps(dict(source="synthetic", target=dict(forward=x, right=y)))
            )
            report = json.loads(subprocess.check_output(command, timeout=20))
            self.assertEqual(report["face_frame"], "strike")
            self.assertEqual(report["landing_miss_m"], 0)

    def test_signed_descent_for_measured_and_synthetic_flights_only(self):
        shot, ref = example()
        for angle in (-90, -3, 0, 90):
            for source in ("independent", "synthetic"):
                result = compare(shot, dict(source=source, target=dict(descent=angle)))
                self.assertAlmostEqual(result["signed_errors"]["descent"], 45 - angle)
        for angle in (-1, 0):
            with self.assertRaises(ValueError):
                compare(
                    shot,
                    dict(
                        source="normalized",
                        target=dict(
                            forward=0.22,
                            right=0.09,
                            peak=0.05,
                            hang=3 / 240,
                            descent=angle,
                        ),
                    ),
                )

    @unittest.skipUnless(
        os.environ.get("ARC_MATERIAL_CHECKOUT"), "Requires pinned engine"
    )
    def test_contact_on_uphill_terrain_can_be_on_the_rise(self):
        from vision.material_review import _simulate

        req = dict(
            ball="golf",
            fps=240,
            surface="fairway",
            terrain=[[-1, 0], [0, 0], [2, 0], [300, 14]],
            delivery=dict(
                club="Driver",
                clubSpeed=100,
                dynamicLoft=4,
                attack=-5,
                path=0,
                face=0,
                side=0,
                height=0,
            ),
        )
        shot = _simulate(os.environ["ARC_MATERIAL_CHECKOUT"], req)
        contact = next(e for e in shot["events"] if e["kind"] == "ground")
        vx, vy, vz = contact["incoming"]
        self.assertGreater(vz, 0)
        forward, right, peak = contact["position"]
        ref = dict(
            source="synthetic",
            target=dict(
                forward=forward,
                right=right,
                peak=peak,
                hang=contact["time"],
                descent=-math.degrees(math.atan2(vz, math.hypot(vx, vy))),
            ),
        )
        for error in compare(shot, ref)["signed_errors"].values():
            self.assertAlmostEqual(error, 0)

    def test_rejects_bad_predictions_and_measurements(self):
        for field, value in [
            ("fps", 30),
            ("engine", "Matched"),
            ("positions_m", [[0, 0, 0]]),
            ("events", [{"kind": "barrier"}]),
        ]:
            shot, ref = example()
            with self.subTest(field=field), self.assertRaises(ValueError):
                compare(dict(shot, **{field: value}), ref)
        for times in [[0], [0.001, 0.001], [0.002, 0.001], [0.05], [math.nan]]:
            shot, ref = example()
            ref["track"] = dict(timeS=times, positionsM=[[0, 0, 0]] * len(times))
            with self.subTest(times=times), self.assertRaises(ValueError):
                compare(shot, ref)
        for key, x in [
            ("descent", -91),
            ("descent", 91),
            ("hang", math.inf),
            ("peak", False),
            ("landingSpinRpm", -1),
        ]:
            shot, ref = example()
            ref["target"][key] = x
            with self.subTest(key=key), self.assertRaises(ValueError):
                compare(shot, ref)

    @unittest.skipUnless(
        os.environ.get("ARC_MATERIAL_CHECKOUT"), "Requires pinned engine"
    )
    def test_live_bridge_preserves_measurement_boundary(self):
        from vision.trackman_replay import forward

        row = dict(
            launch=dict(speed=100, loft=22, direction=-1, spin=5000, axis=2),
            delivery=dict(
                club="7 Iron",
                clubSpeed=81,
                dynamicLoft=25,
                attack=-4,
                path=0,
                face=0,
                side=0,
                height=0,
            ),
        )
        _, [(launch, club)] = forward(os.environ["ARC_MATERIAL_CHECKOUT"], [row], {})
        ref = dict(
            source="normalized",
            target=dict(forward=120, right=-2, peak=25, hang=5, descent=40),
        )
        for mode, shot in [("supplied_launch", launch), ("club", club)]:
            result = compare(shot, ref)
            self.assertEqual(result["mode"], mode)
            self.assertAlmostEqual(
                result["signed_errors"]["hang"], shot["summary"]["hangS"] - 5
            )
            self.assertLess(
                abs(result["signed_errors"]["peak"] + 25 - shot["summary"]["apexM"]),
                0.0002,
            )
