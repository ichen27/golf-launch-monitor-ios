import json
import unittest

from vision.temporal_benchmark import LIMITS, summarize


def observation(
    event,
    *,
    family="shared",
    view="behind",
    kind="strike",
    detected=True,
    extra=0,
    error=None,
    tee=0,
    duration=1.0,
    **fields,
):
    return dict(
        event_id=event,
        family_id=family,
        club="Driver",
        view=view,
        kind=kind,
        tee_mm=tee,
        detected=detected,
        extra=extra,
        frame_error=error,
        duration_s=duration,
        **fields,
    )


class TemporalBenchmarkTests(unittest.TestCase):
    def test_all_attempts_extra_triggers_and_timing(self):
        rows = [
            observation("a", error=-1),
            observation("b", error=2, extra=1),
            observation("c", family="other", detected=False),
            observation("d", extra=2, kind="practice"),
            observation("e", kind="whiff", detected=False),
        ]
        result = summarize(rows)
        json.dumps(result, allow_nan=False)
        p = result["by_view"]["behind"]
        self.assertEqual(
            (p["strikes"], p["missed"], p["detected"], p["controls"]), (3, 1, 2, 2)
        )
        self.assertEqual(p["recall"], 2 / 3)
        self.assertEqual(
            (p["false_controls"], p["extra"], p["false_triggers"]), (1, 3, 4)
        )
        self.assertEqual(p["false_per_hour"], 4 * 3600 / 5)
        t = p["timing"]
        self.assertEqual((t["bias"], t["mae"], t["n"]), (0.5, 1.5, 2))
        self.assertAlmostEqual(t["p95"], 1.95)
        self.assertEqual((t["within_one_rate"], t["coverage"]), (1 / 3, 2 / 3))
        family = p["family_rates"]["all_strikes_detected"]
        self.assertEqual((family["n"], family["k"]), (2, 1))
        self.assertLess(family["wilson95"][0], 0.5)
        self.assertGreater(family["wilson95"][1], 0.5)
        self.assertEqual(p["family_rates"]["any_false_trigger"]["k"], 1)
        self.assertEqual(set(p["targets"]), set(LIMITS))
        self.assertFalse(any(p["targets"].values()))
        self.assertIsNone(p["targets"]["timing_mae_frames"])
        self.assertIsNone(p["fields"]["spin_rpm"]["mae"])

    def test_view_counts_and_conditional_error_targets(self):
        ref = dict(ball_mph=105, elevation_deg=19, direction_deg=-1, spin_rpm=3200)
        data = {name: dict(value=value, source="image") for name, value in ref.items()}
        data["ball_mph"]["value"] += 2
        data["elevation_deg"]["value"] -= 1.5
        data["spin_rpm"] = dict(value=3700, source="inferred")
        rows = [
            observation("a", error=1, reference=ref, readings=data),
            observation(
                "a", view="trail", error=-1, reference=ref, readings={"values": data}
            ),
            observation(
                "b", family="other", view="trail", tee=35, detected=False, reference=ref
            ),
        ]
        result = summarize(rows)
        self.assertTrue(
            all(result["by_view_club"]["behind"]["Driver"]["targets"].values())
        )
        self.assertEqual(result["by_club"]["Driver"]["events"], 2)
        self.assertEqual(result["by_tee"]["ground"]["events"], 1)
        self.assertEqual(result["by_tee"]["medium"]["missed"], 1)
        trail = result["by_view"]["trail"]
        self.assertEqual(trail["launch"]["coverage"], 0.5)
        self.assertFalse(trail["targets"]["launch_coverage"])
        self.assertEqual(trail["fields"]["spin_rpm"]["mae"], 500)
        self.assertIsNone(trail["targets"]["spin_rpm_mae"])
        self.assertEqual(
            result["measurement"]["panels"][1]["joint"]["launch"]["no_read"], 1
        )

    def test_no_data_does_not_pass_and_no_archive_hour_rate(self):
        row = observation("x", kind="control", duration=3600)
        p = summarize([row])["overall"]
        self.assertEqual(p["false_per_hour"], 1)
        self.assertFalse(p["targets"]["false_per_hour"])
        self.assertIsNone(p["targets"]["recall"])
        replay = summarize([row], mode="replay", split="dev")["by_view"]["behind"]
        self.assertIsNone(replay["false_per_hour"])
        self.assertIsNone(replay["targets"]["false_per_hour"])
        self.assertNotIn("family_rates", replay)
        self.assertFalse(any(replay["targets"].values()))

    def test_rejects_invalid_or_ambiguous_matches(self):
        first = observation("a")
        for invalid in (
            [],
            [first, first],
            [first, observation("a", view="lead", tee=1)],
            [observation("a", tee=103)],
            [observation("a", detected=1)],
            [observation("a", detected=False, error=0)],
            [observation("a", extra=-1)],
            [observation("a", error=float("nan"))],
            [observation("a", duration=-1)],
            [observation("a", kind="whiff", error=1)],
            [
                observation(
                    "a",
                    detected=False,
                    readings={"ball_mph": {"value": 100, "source": "image"}},
                )
            ],
        ):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                summarize(invalid)
