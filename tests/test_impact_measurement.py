"""Synthetic metrology fixtures. These do not use simulated shot outputs."""

import unittest
from copy import deepcopy

import numpy as np
from scipy.spatial.transform import Rotation

from vision.impact_measurement import measure, rotation_input

# Surveyed in head coordinates, relative to the center of mass.
MARKERS = np.array(
    [
        [-0.022, -0.035, -0.013],
        [0.003, 0.045, -0.018],
        [0.004, -0.038, 0.021],
        [-0.023, 0.028, 0.017],
        [-0.016, 0.005, 0.025],
    ]
)
STRIKE = np.array([0.014, 0.012, 0.006])
INERTIA = np.array(
    [
        [0.00032, -0.00001, 0.00002],
        [-0.00001, 0.00014, 0.00001],
        [0.00002, 0.00001, 0.00034],
    ]
)
OMEGA = np.array([2.0, -20.0, 12.0])
VELOCITY = np.array([39.0, -1.0, -4.0])
RADIUS = 0.021335


def observation(frame=None, ball_speed=58.0):
    """Two constant-twist fitting windows in an arbitrary laboratory frame."""
    if frame is None:
        frame = np.eye(3)
    origin = np.array([0.6, -0.8, 0.15])
    touch = 0.0
    release = touch + 0.00045

    def window(pre):
        start = touch if pre else release
        offsets = (np.arange(-8, 0) if pre else np.arange(1, 9)) / 20_000
        omega = OMEGA if pre else np.array([4.0, -75.0, 98.0])
        velocity = VELOCITY if pre else np.array([28.5, -1.0, -4.1])
        center = origin if pre else origin + frame @ [0.015, -0.00045, -0.0018]
        ball = center + frame @ (STRIKE + [RADIUS, 0, 0])
        outgoing = np.zeros(3) if pre else frame @ [ball_speed, 0.0, 0.6]
        heads = []
        for dt in offsets:
            orientation = frame @ Rotation.from_rotvec(dt * omega).as_matrix()
            heads.append(
                (center + frame @ velocity * dt + MARKERS @ orientation.T).tolist()
            )
        return dict(
            timeS=(start + offsets).tolist(),
            headM=heads,
            ballM=[(ball + dt * outgoing).tolist() for dt in offsets],
        )

    return dict(
        firstTouchS=touch,
        separationS=release,
        markersM=MARKERS.tolist(),
        strikeM=STRIKE.tolist(),
        headMassKg=0.255,
        headInertiaKgM2=INERTIA.tolist(),
        ballMassKg=0.04593,
        ballRadiusM=RADIUS,
        before=window(True),
        after=window(False),
    )


class ImpactMeasurementTests(unittest.TestCase):
    def test_rotation_changes_both_contact_speeds_and_incoming_energy(self):
        record = observation()
        result = measure(record)
        np.testing.assert_allclose(
            result["rotationInput"]["headOmegaRadS"], OMEGA, atol=0.01
        )
        # Normal component of omega cross r is pitch * height - yaw * toe.
        approach = 39 - 20 * 0.006 - 12 * 0.012
        separation = 58 - (28.5 - 75 * 0.006 - 98 * 0.012)
        self.assertAlmostEqual(result["approachMps"], approach, delta=0.001)
        self.assertAlmostEqual(result["separationMps"], separation, delta=0.001)
        self.assertAlmostEqual(
            result["normalRestitution"], separation / approach, delta=0.0001
        )
        incoming = (0.255 * (VELOCITY @ VELOCITY) + OMEGA @ INERTIA @ OMEGA) / 2
        translation = 0.04593 * (58**2 + 0.6**2) / 2
        self.assertAlmostEqual(result["incomingHeadJ"], incoming, delta=0.001)
        self.assertAlmostEqual(result["ballTranslationJ"], translation, delta=0.001)
        self.assertAlmostEqual(
            result["translationFraction"], translation / incoming, delta=0.00001
        )
        self.assertNotIn("ballSpinJ", result)
        self.assertNotIn("ballEnergyFraction", result)

    def test_local_rotation_and_normal_restitution_survive_a_change_of_lab_axes(self):
        frame = Rotation.from_rotvec([0.27, -0.41, 0.84]).as_matrix()
        result = measure(observation(frame))
        control = measure(observation())
        np.testing.assert_allclose(
            result["rotationInput"]["headOmegaRadS"], OMEGA, atol=0.01
        )
        for key in [
            "approachMps",
            "separationMps",
            "normalRestitution",
            "incomingHeadJ",
            "ballTranslationJ",
        ]:
            self.assertAlmostEqual(result[key], control[key], delta=1e-6)

    def test_outcomes_are_measurement_labels_only(self):
        before = measure(observation())
        changed = observation(ball_speed=56.0)
        changed.update(ballOmegaRadS=[0.0, -500.0, 100.0], ballInertiaKgM2=8.3e-6)
        after = measure(changed)
        self.assertEqual(set(after["rotationInput"]), {"headOmegaRadS"})
        self.assertEqual(before["rotationInput"], after["rotationInput"])
        self.assertLess(after["normalRestitution"], before["normalRestitution"])
        spin = 0.5 * 8.3e-6 * (500**2 + 100**2)
        self.assertAlmostEqual(after["ballSpinJ"], spin)
        self.assertAlmostEqual(
            after["ballEnergyFraction"],
            (after["ballTranslationJ"] + spin) / after["incomingHeadJ"],
        )

    def test_invalid_timing_across_both_windows(self):
        for field in ["before", "after"]:
            for case in ["sparse", "duplicate", "contact", "gap", "extrapolation"]:
                with self.subTest(field=field, case=case):
                    item = observation()
                    win = item[field]
                    times = win["timeS"]
                    if case == "sparse":
                        item[field] = {name: values[:4] for name, values in win.items()}
                    elif case == "duplicate":
                        times[2] = times[1]
                    elif case == "contact":
                        if field == "before":
                            times[-1] = item["firstTouchS"]
                        else:
                            times[0] = item["separationS"]
                    elif case == "gap":
                        if field == "before":
                            times[0] -= 0.0002
                        else:
                            times[-1] += 0.0002
                    else:
                        delta = -0.0003 if field == "before" else 0.0003
                        win["timeS"] = [time + delta for time in times]
                    with self.assertRaises(ValueError):
                        measure(item)

    def test_incomplete_spin_bad_inertia_and_invalid_marker_geometry(self):
        for fields in [
            dict(ballOmegaRadS=[0, -500, 0]),
            dict(ballInertiaKgM2=8.3e-6),
            dict(headInertiaKgM2=np.diag([0.0001, 0.0001, 0.0005]).tolist()),
            dict(headInertiaKgM2=np.diag([0.0001, 0.0001, -0.00001]).tolist()),
            dict(markersM=[[0, i * 0.01, 0] for i in range(len(MARKERS))]),
            dict(strikeM=[0.01, 0.0]),
            dict(separationS=0.0),
        ]:
            with self.subTest(fields=fields), self.assertRaises(ValueError):
                measure({**observation(), **fields})

    def test_bad_coordinates_and_failed_registration_are_rejected(self):
        base = observation()
        for case in ["unmatched", "nonfinite", "noisy", "misregistered"]:
            with self.subTest(case=case):
                item = deepcopy(base)
                if case == "unmatched":
                    item["after"]["headM"][2].pop()
                elif case == "nonfinite":
                    item["before"]["ballM"][0][0] = float("nan")
                elif case == "noisy":
                    item["after"]["headM"][3][1][2] += 0.03
                else:
                    for center in item["before"]["ballM"]:
                        center[1] += 0.02
                with self.assertRaises(ValueError):
                    measure(item)

    def test_forward_input_uses_only_preimpact_markers(self):
        record = observation()
        before = record["before"]
        del before["ballM"]
        result = rotation_input(record["markersM"], before, record["firstTouchS"])
        np.testing.assert_allclose(result["headOmegaRadS"], OMEGA, atol=1e-8)
        for i, dt in enumerate(before["timeS"]):
            rotation = Rotation.from_rotvec([0, -750 * dt, 0]).as_matrix()
            before["headM"][i] = (MARKERS @ rotation.T + VELOCITY * dt).tolist()
        with self.assertRaisesRegex(ValueError, "solver range"):
            rotation_input(record["markersM"], before, record["firstTouchS"])

    def test_release_discontinuity_and_unphysical_rebound(self):
        for fields in [("ballM",), ("headM",), ("ballM", "headM")]:
            record = observation()
            for field in fields:
                data = record["after"]
                data[field] = (np.array(data[field]) + [0.0, 0.5, 0.0]).tolist()
            with self.assertRaisesRegex(ValueError, "Discontinuous"):
                measure(record)
        self.assertFalse(measure(observation())["outsidePassiveRange"])
        high = measure(observation(ball_speed=80))
        self.assertGreater(high["normalRestitution"], 1)
        self.assertTrue(high["outsidePassiveRange"])

    def test_release_surface_and_orientation_checks(self):
        record = observation()
        after = record["after"]
        after["ballM"] = (np.array(after["ballM"]) + [0.006, 0, 0]).tolist()
        with self.assertRaisesRegex(ValueError, "separation geometry"):
            measure(record)
        record = observation()
        after = record["after"]
        transform = Rotation.from_rotvec([0.30, 0, 0]).as_matrix()
        for i, t in enumerate(after["timeS"]):
            center = np.array([0.615, -0.80045, 0.1482]) + np.array(
                [28.5, -1.0, -4.1]
            ) * (t - record["separationS"])
            after["headM"][i] = (
                (np.array(after["headM"][i]) - center) @ transform.T + center
            ).tolist()
        with self.assertRaisesRegex(ValueError, "orientation"):
            measure(record)
