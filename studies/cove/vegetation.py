"""Six independent coastal plants. Geometry uses yards, Y up, and sRGB vertex tints."""

from math import cos, sin, tau
from random import Random

import numpy as np

UP = np.array([0.0, 1.0, 0.0])
TURN = tau * 0.38196601125


def radial(angle):
    return np.array([cos(angle), 0.0, sin(angle)])


def unit(v):
    return v / np.linalg.norm(v)


def mix(a, b, t):
    return a * (1 - t) + b * t


def rgb(hexcode):
    return np.array(list(bytes.fromhex(hexcode)), float)


class Plant:
    def __init__(self, seed):
        self.rand = Random(seed).uniform
        self.points, self.colors, self.faces = [], [], []

    def add(self, p, c):
        self.points.append(p)
        self.colors.append(c)
        return len(self.points) - 1

    def mesh(self):
        return (
            np.array(self.points, "f"),
            np.array(self.faces, "i"),
            (np.clip(self.colors, 0, 255) / 255).astype("f"),
        )

    def spear(self, a, b, wing, color, gradient=1.23):
        """A double-sided tapered blade. The broader end meets its stem."""
        i = self.add(a - wing, color * 0.8)
        self.add(a + wing, color)
        self.add(b, color * gradient)
        self.faces.append((i, i + 1, i + 2))

    def petal(self, a, b, wing, color, bend=0.5, gradient=1.25):
        m = mix(a, b, bend)
        i = self.add(a, color * 0.65)
        self.add(m - wing, color)
        self.add(m + wing, color * 0.89)
        self.add(b, color * gradient)
        self.faces.extend(((i, i + 1, i + 2), (i + 2, i + 1, i + 3)))

    def limb(self, path, widths, n=5):
        # Parallel transport keeps bark grooves aligned around crooked joints.
        a = radial(self.rand(0, tau))
        stain = [self.rand(0.68, 1.14) for _ in range(n)]
        for j, (p, r) in enumerate(zip(path, widths, strict=True)):
            axis = unit(path[min(len(path) - 1, j + 1)] - path[max(j - 1, 0)])
            b = unit(np.cross(axis, a))
            a = np.cross(b, axis)
            start = len(self.points)
            for k, tone in enumerate(stain):
                theta = tau * k / n
                side = a * cos(theta) + b * sin(theta)
                bark = rgb("836853") * tone * (0.96 + side[1] * 0.22)
                self.add(p + side * r * (0.72 + tone * 0.28), bark)
                if j:
                    i, h = start + k, start + (k + 1) % n
                    self.faces.extend(((i - n, h - n, h), (h, i, i - n)))
        for k in range(2, n):
            self.faces.append((start, start + k - 1, start + k))

    def roots(self, r):
        for i in range(7):
            d = radial(TURN * i)
            self.limb(
                [
                    UP * r,
                    (d * 0.89 + UP * 0.33) * r,
                    d * r * self.rand(1.29, 2.12) - UP * 0.11,
                ],
                [r * 0.53, r * 0.34, r * 0.03],
                6,
            )

    def spray(self, a, vector, breadth, color, twist):
        # Fold a broken fan around a central rachis, then split into tips.
        side = unit(np.cross(UP, vector))
        wing = (side * cos(twist) + unit(np.cross(vector, side)) * sin(twist)) * breadth
        ridge = unit(np.cross(wing, vector)) * breadth * 0.29
        self.petal(a, a + vector, wing * 0.63, color, 0.61)
        for k in range(6):
            t = 0.07 + 0.129 * k
            origin = a + vector * t
            for sign in (1, -1):
                width = self.rand(0.62, 1.17) * (1 - (2 * t - 0.8) ** 2 * 0.59)
                tip = (
                    origin
                    + vector * self.rand(0.25, 0.56)
                    + sign * width * wing
                    + ridge * self.rand(-1.1, 1.25)
                )
                self.petal(
                    origin,
                    tip,
                    vector * 0.112 - sign * wing * 0.126,
                    color * self.rand(0.82, 1.13),
                )

    def cypress(self):
        # A split trunk, leeward leader and a handful of broad, terraced fans.
        self.roots(0.71)
        stem = np.array(
            [
                [0.0, -0.1, 0],
                [-0.07, 0.52, 0.03],
                [-0.47, 1.75, 0.20],
                [-1.39, 2.69, 0.04],
                [-1.83, 4.27, 0.17],
                [-2.5, 5.63, -0.36],
                [-2.46, 7.7, -0.18],
            ]
        )
        self.limb(stem, [0.75, 0.56, 0.51, 0.43, 0.35, 0.26, 0.12], 15)
        # Trunk attachment, crook, centre of the shelf and its reach.
        branches = [
            (2, (0.71, 2.54, -0.95), (2.94, 4.78, -2.59), 1.59),
            (3, (-3.84, 3.4, -0.8), (-6.43, 5.28, -2.21), 1.59),
            (3, (-0.24, 3.68, 1.93), (1.87, 5.63, 3.35), 1.97),
            (3, (-1.82, 4.81, -2.11), (-1.28, 5.87, -4.13), 1.72),
            (4, (-3.23, 4.86, 1.78), (-5.55, 6.33, 3.83), 1.52),
            (4, (-0.18, 5.22, -0.46), (2.53, 6.59, 0.45), 1.54),
            (4, (-4.76, 5.69, 0.01), (-7.91, 6.82, 0.72), 1.85),
            (5, (-1.08, 6.33, 1.52), (-1.05, 7.79, 3.61), 1.92),
            (5, (-3.58, 6.35, -1.56), (-4.89, 7.76, -2.48), 1.69),
            (5, (-1.0, 7.72, -1.45), (0.07, 8.46, -1.59), 1.37),
            (6, (-3.54, 8.16, 0.14), (-4.67, 8.71, 0.65), 1.68),
            (6, (-2.14, 8.31, 0.01), (-2.15, 9.05, 0.01), 1.59),
        ]
        for index, crook, centre, span in branches:
            a, b, c = stem[index], np.array(crook), np.array(centre)
            r = 0.213 if index < 5 else 0.151
            self.limb(
                [a, mix(a, b, 0.48) - UP * 0.18, b, mix(b, c, 0.57) - UP * 0.29, c],
                [r, r * 0.87, r * 0.75, r * 0.53, 0.068],
                8,
            )
            for j in range(5):
                angle = TURN * j + index
                direction = radial(angle)
                end = (
                    c
                    + direction * span * self.rand(0.59, 1.01)
                    + UP * self.rand(-0.05, 0.59)
                    if j
                    else c + UP * 0.9
                )
                self.limb(
                    [c, mix(c, end, 0.55) - UP * 0.23, end], [0.064, 0.044, 0.012], 4
                )
                tone = self.rand(0.03, 0.39) + 0.062 * (end[1] - 5)
                shade = mix(rgb("24473a"), rgb("849c53"), tone)
                for k in range(9):
                    ray = radial(TURN * k + angle)
                    reach = self.rand(0.84, 1.44)
                    vec = (ray + direction * 0.22 + UP * self.rand(0.04, 0.73)) * reach
                    self.spray(
                        end,
                        vec,
                        reach * self.rand(0.33, 0.60),
                        shade * (0.89 + vec[1] * 0.28),
                        self.rand(-1.17, 1.12),
                    )
        return self.mesh()

    def pine(self):
        self.roots(0.47)
        trunk = [np.array([0.0, -0.12, 0]), UP * 0.45]
        radii = [0.52, 0.36]
        for i in range(12):
            t = i / 11
            trunk.append(
                np.array([-0.68 * sin(4 * t + 0.2), 2.5 + 10.8 * t, 0.34 * sin(7 * t)])
            )
            radii.append(mix(0.32, 0.036, t))
        self.limb(trunk, radii, 12)
        for layer, node in enumerate(trunk[2:]):
            t = layer / 11
            for branch in range(5 if layer < 9 else 4):
                theta = layer * TURN + branch * tau / 5 + self.rand(-0.33, 0.33)
                d = radial(theta)
                span = self.rand(2.6, 4.03) * (1 - t) ** 0.72 + 0.24
                mid = node + d * span * 0.55 + UP * span * self.rand(-0.19, 0.03)
                tip = node + d * span + UP * self.rand(-0.2, 0.61)
                self.limb([node, mid, tip], [0.033 * span, 0.021 * span, 0.009], 5)
                for k in range(10):
                    f = (k + 1) / 10
                    start = (
                        mix(node, mid, 2 * f) if f < 0.5 else mix(mid, tip, 2 * f - 1)
                    )
                    side = radial(theta + (-1 if k % 2 else 1) * self.rand(0.48, 1.35))
                    twig = (
                        (side * 0.68 + d * 0.3 + UP * self.rand(0.15, 0.92))
                        * self.rand(0.71, 1.42)
                        * (1.13 - t * 0.46)
                    )
                    tone = self.rand(0.04, 0.33) + 0.28 * t + 0.21 * f
                    self.spray(
                        start,
                        twig,
                        self.rand(0.36, 0.65) * (1.18 - t * 0.59),
                        mix(rgb("193c34"), rgb("719659"), tone),
                        self.rand(-1.26, 1.24),
                    )
        return self.mesh()

    def willow(self):
        self.roots(0.64)
        stem = np.array(
            [
                [0.0, -0.1, 0.0],
                [0.06, 0.47, -0.08],
                [0.22, 1.66, 0.0],
                [0.05, 2.56, 0.06],
                [-0.46, 3.98, 0.21],
                [-0.29, 5.17, 0.12],
                [-0.45, 6.47, 0.56],
            ]
        )
        self.limb(stem, [0.72, 0.52, 0.46, 0.41, 0.32, 0.21, 0.13], 14)
        for j in range(12):
            t = j / 11
            d = radial(j * TURN)
            origin = stem[2 + j // 3]
            elbow = origin + d * self.rand(0.83, 1.67) + UP * 1.7
            crown = UP * (6.59 + 3.15 * t) + d * (4.6 - 3.4 * t)
            self.limb(
                [origin, elbow, mix(elbow, crown, 0.63) + UP * 0.53, crown],
                [0.19, 0.14, 0.094, 0.046],
                7,
            )
            for fork in range(3):
                theta = TURN * j + (fork - 1) * 1.16
                span = radial(theta) * self.rand(1.3, 1.81)
                start = crown + span + UP * self.rand(-0.45, 0.17)
                knee = crown + span * 0.56 + UP * self.rand(0.33, 0.73)
                self.limb([crown, knee, start], [0.073, 0.039, 0.012], 4)
                shade = mix(
                    rgb("426139"), rgb("b2bc63"), self.rand(0.04, 0.52) + t * 0.36
                )
                for k in range(4):
                    ray = radial(theta + TURN * k)
                    self.spray(
                        knee,
                        ray * self.rand(1.09, 1.74) + UP * self.rand(0.02, 0.56),
                        0.62,
                        shade,
                        self.rand(-0.81, 0.81),
                    )
                for k in range(9):
                    ray = radial(theta + TURN * k)
                    reach = min(start[1] - 0.62, self.rand(2.5, 6.89))
                    tint = shade * self.rand(0.83, 1.12)
                    sail = start
                    for m in range(6):
                        f = (m + 1) / 6
                        end = (
                            start
                            + (ray * 1.05 + span * 0.32) * (1 - (1 - f) ** 5)
                            - UP * reach * f**1.4
                        )
                        end += radial(3 * m + k) * 0.07
                        width = 0.17 * (1.38 - f)
                        self.petal(
                            sail, end, radial(k + 0.4 * m) * width, tint, 0.42, 1.04
                        )
                        for sign in (-1, 1):
                            a = mix(sail, end, 0.24)
                            tip = end + ray * sign * width * 1.7 - UP * 0.24
                            self.spear(
                                a, tip, radial(2.44 * k + 0.27 * m) * width * 0.53, tint
                            )
                        sail = end
        return self.mesh()

    def fescue(self):
        for i in range(34):
            angle = TURN * i
            d = radial(angle)
            base = d * self.rand(0, 0.13)
            height = self.rand(0.21, 0.39)
            mid = base + d * 0.054 + UP * height * 0.76
            tip = mid + d * self.rand(0.053, 0.164) + UP * self.rand(-0.08, 0.14)
            color = mix(rgb("918644"), rgb("deb772"), self.rand(0, 1))
            wing = radial(angle + 1.35) * self.rand(0.007, 0.014)
            self.spear(base, mid, wing, color, 0.95)
            self.spear(mid, tip, wing * 0.69, color)
        for i in range(6):
            d = radial(i * TURN)
            h = self.rand(0.44, 0.64)
            tip = UP * h + d * 0.114
            self.spear(d * 0.04, tip, radial(i * TURN + 1.5) * 0.005, rgb("c9a55e"))
            for k in range(4):
                a = tip * (1 - k * 0.031)
                self.petal(
                    a,
                    a + d * 0.037 + UP * (0.051 - k * 0.01),
                    radial(k * TURN) * 0.007,
                    rgb("eac880"),
                )
        return self.mesh()

    def flowers(self, lupine):
        # Lupines bear tall racemes and palmate leaves. Broom is low,
        # with arching sprays of paired, pale gold blossoms.
        for i in range(6 if lupine else 9):
            d = radial(TURN * i)
            stem = d * 0.029
            if lupine:
                tip = UP * self.rand(0.44, 0.69) + d * self.rand(0.09, 0.21)
            else:
                tip = UP * self.rand(0.22, 0.53) + d * self.rand(0.12, 0.29)
            self.spear(stem, tip, radial(1.57 + TURN * i) * 0.008, rgb("607038"))
            for k in range(10):
                ray = radial(k * TURN + i)
                base = mix(
                    stem, tip, 0.22 + 0.27 * (k // 5) if lupine else 0.11 + 0.066 * k
                )
                length = self.rand(0.07, 0.125)
                leaf = mix(rgb("325542"), rgb("819546"), self.rand(0, 1))
                self.petal(
                    base,
                    base + (ray + UP * 0.69) * length,
                    radial(k * TURN + i + 1.57) * 0.016,
                    leaf,
                    0.69,
                )
            if lupine:
                for k in range(22):
                    f = k / 21
                    base = mix(stem, tip, 0.61 + f * 0.39)
                    ray = radial(TURN * k)
                    top = base + ray * mix(0.054, 0.016, f) + UP * 0.029
                    shade = mix(rgb("5545a4"), rgb("cab3e7"), f**1.5)
                    self.petal(base, top, radial(TURN * k + 1.57) * 0.024, shade, 0.68)
            else:
                for k in range(5):
                    base = mix(stem, tip, 1 - 0.074 * k)
                    top = base + radial(k * TURN) * 0.037 + UP * 0.029
                    for side in (-1, 1):
                        self.petal(
                            base,
                            top + d * side * 0.024,
                            radial(1.8 * k) * 0.019,
                            rgb("f1c54e"),
                            0.69,
                        )
        return self.mesh()


def specimens():
    return {
        "cypress": Plant(142).cypress(),
        "pine": Plant(932).pine(),
        "willow": Plant(426).willow(),
        "fescue": Plant(287).fescue(),
        "lupine": Plant(532).flowers(True),
        "broom": Plant(992).flowers(False),
    }
