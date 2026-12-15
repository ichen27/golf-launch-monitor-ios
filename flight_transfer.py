"""Offline residual calibration for still-air, forward regulation-ball flights.

Fit with FlightTransfer(coefficients).fit(train_x, train_y) and predict on a
different date. Estimate coefficients from training data only. Targets must
refer to the same launch convention, surface and atmospheric conditions.
The total-distance model learns the reference system's typical rollout.
"""

import numpy as np
from sklearn.kernel_ridge import KernelRidge

from flight import HIGH, LOW, OUTPUTS, simulate

TARGETS = OUTPUTS + ("total_yd", "total_side_yd", "curve_yd")


def _matrix(rows, width):
    values = np.asarray(rows, dtype=float)
    if (
        values.ndim != 2
        or not len(values)
        or values.shape[1] != width
        or not np.isfinite(values).all()
    ):
        raise ValueError(f"Expected a nonempty matrix of {width} finite columns")
    return values


def _curve(distance, side, heading):
    """Rotate signed lateral displacement into the launch frame."""
    forward = np.sqrt(np.maximum(distance**2 - side**2, 0))
    return side * np.cos(heading) - forward * np.sin(heading)


def _side(distance, curve, heading):
    forward = np.sqrt(np.maximum(distance**2 - curve**2, 0))
    return curve * np.cos(heading) + forward * np.sin(heading)


class FlightTransfer:
    """Estimate airborne flight and subsequent travel from five launch values."""

    def __init__(self, coefficients):
        values = np.asarray(coefficients, dtype=float)
        if values.shape != (5,) or not np.all((values >= LOW) & (values <= HIGH)):
            raise ValueError("Invalid aerodynamic coefficients")
        self.coefficients = values.copy()
        self._air = None
        self._roll = None

    def _inputs(self, x):
        # Simulate in a single coordinate frame, reflecting left-curving shots.
        launch = x.copy()
        launch[:, 2] = 0
        launch[:, 4] = np.abs(launch[:, 4])
        baseline = simulate(launch, self.coefficients, dt=0.015)
        speed, elevation, heading, rpm, tilt = x.T
        if np.any(abs(heading) >= 90):
            raise ValueError("Expected forward launch directions")
        angle = np.radians(tilt)
        # Keep the five kernel inputs on comparable scales.
        features = np.column_stack(
            (speed / 60, elevation / 27, rpm / 4000, np.cos(angle), baseline[:, 4] / 45)
        )
        # Force errors grow with speed squared. Scale side residuals separately
        # so rare, large bends do not dominate near-straight examples.
        s = np.minimum((speed / 90) ** 2, 3)
        bend = abs(np.sin(angle))
        air_scale = np.column_stack((s, s * (0.1 + bend), s, s, s))
        roll_scale = np.column_stack((np.ones(len(x)), 0.05 + bend))
        sign = np.where((rpm == 0) | (abs(tilt) == 180), 0, np.sign(tilt))
        return features, baseline, air_scale, roll_scale, sign, np.radians(heading)

    def fit(self, x, y):
        """Use N×5 launch measurements and matching N×8 rows in TARGETS order."""
        x = _matrix(x, 5)
        y = _matrix(y, len(TARGETS))
        if len(x) != len(y):
            raise ValueError("Need one target per launch")
        carry, side, peak, hang, landing, total, total_side, _ = y.T
        if (
            np.any(abs(side) > carry + 1e-6)
            or np.any(abs(total_side) > total + 1e-6)
            or np.any(peak < 0)
            or np.any(hang <= 0)
            or np.any((landing < 0) | (landing > 90))
        ):
            raise ValueError("Invalid flight measurements")
        features, baseline, air_scale, roll_scale, sign, heading = self._inputs(x)
        # Derive both bends from endpoints to preserve geometric consistency.
        # The supplied curve column stays available for independent scoring.
        bend = _curve(carry, side, heading)
        end_bend = _curve(total, total_side, heading)
        air = np.column_stack((carry, sign * bend, peak, hang, landing))
        roll = np.column_stack((total - carry, sign * (end_bend - bend)))
        self._air = KernelRidge(kernel="rbf", gamma=1.0, alpha=0.02).fit(
            features, (air - baseline) / air_scale
        )
        self._roll = KernelRidge(kernel="rbf", gamma=0.35, alpha=0.02).fit(
            features, roll / roll_scale
        )
        return self

    def predict(self, x):
        """Accept N×5 rows of mph, elevation °, direction °, rpm and signed axis °."""
        if self._air is None or self._roll is None:
            raise RuntimeError("Fit the flight estimator before predicting")
        x = _matrix(x, 5)
        features, baseline, air_scale, roll_scale, sign, heading = self._inputs(x)
        air = baseline + self._air.predict(features) * air_scale
        roll = self._roll.predict(features) * roll_scale
        carry = np.maximum(air[:, 0], 0.01)
        bend = np.clip(sign * air[:, 1], -carry, carry)
        total = carry + np.maximum(roll[:, 0], 0)
        end_bend = np.clip(bend + sign * roll[:, 1], -total, total)
        return np.column_stack(
            (
                carry,
                _side(carry, bend, heading),
                np.maximum(air[:, 2:4], 0),
                np.clip(air[:, 4], 0, 90),
                total,
                _side(total, end_bend, heading),
                bend,
            )
        )
