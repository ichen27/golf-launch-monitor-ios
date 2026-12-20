"""Local review pass for handle and shaft crossings on a fixed reference rig."""

import numpy as np
from scipy.spatial.transform import Rotation
from scipy.stats import qmc

from vision.video_club_assets import wrist_offsets
from vision.video_swing_rig import _LOWER, _UPPER, _norm, _unit


def _pose(shoulder, wrist, original, twist, sign):
    """Use the nearest bend plane and a small optional elbow swivel."""
    ray = wrist - shoulder
    d = _norm(ray)
    direction = _unit(ray)
    along = (_UPPER**2 - _LOWER**2 + d * d) / (2 * d)
    height = np.sqrt(np.maximum(0.0, _UPPER**2 - along**2))
    old = original[:, 1] * sign
    normal = _unit(old - direction * (direction * old).sum(1, keepdims=True))
    normal = Rotation.from_rotvec(direction * twist[:, None]).apply(normal)
    bend = np.cross(normal, direction)
    elbow = shoulder + direction * along + height * bend

    def frame(bone):
        x = _unit(bone) * sign
        y = sign * normal
        return np.stack([x, y, np.cross(x, y)], axis=2)

    return elbow, frame(elbow - shoulder), frame(wrist - elbow)


def _turn(rotation):
    return Rotation.from_matrix(rotation).magnitude()


def repair(
    keys,
    xyz,
    rotations,
    centers,
    axes,
    head,
    lefty,
    length,
    impact,
    original_center=None,
    *,
    accept_pose=None,
):
    """Adjust marked samples only, preserving arm reach and the strike pose.

    Candidate poses minimise change from the original and its neighbours.
    Capsule distances guide the search. Check the resulting skinned triangles
    separately. Unresolved poses remain in the review list.
    """
    if not keys:
        return
    if min(keys) < 0 or max(keys) >= len(xyz) or impact in keys:
        raise ValueError("Review keys must lie within the clip and exclude impact")
    rng = qmc.Sobol(8, scramble=True, seed=18).random_base2(12) * 2 - 1
    # Separate small elbow swivels, pure changes of roll, and coupled changes.
    rng[:160, :6] = 0
    rng[160:320, :5] = 0
    rng[320:480, :3] = 0
    rng[0] = 0
    if accept_pose:
        # Include gentle translations with no extra roll or elbow twist.
        # Fine changes are often sufficient to clear a garment seam.
        rng[:480, 6:] *= 0.35
        rng[480:960, 3:] = 0
        rng[480:960, :3] *= 0.42
        rng[960:1680] *= 0.35
    delta = rng * np.array([0.060, 0.060, 0.060, 0.130, 0.130, 0.088, 0.44, 0.44])
    if original_center is not None:
        # A second review uses smaller displacements around the first solution.
        delta *= np.array([0.64, 0.64, 0.64, 0.60, 0.60, 0.85, 0.75, 0.75])
    offsets = wrist_offsets(lefty)
    face = head.mean(0)
    for k in keys:
        idx = [i for i in (k - 1, k + 1) if 0 <= i < len(xyz)]
        basis = axes[k] @ Rotation.from_rotvec(delta[:, 3:6]).as_matrix()
        shift = centers[k] + delta[:, :3]
        local = offsets @ basis.transpose(0, 2, 1)
        # Project only toward overextended shoulders, never change grip width.
        for _ in range(4):
            for i, j in enumerate((6, 10)):
                v = shift + local[:, i] - xyz[k, j]
                shift -= _unit(v) * np.maximum(_norm(v) - (_UPPER + _LOWER - 0.0001), 0)
        shaft = -basis[:, :, 2]
        wrist = shift[:, None] + local
        valid = np.ones(len(shift), bool)
        penalty = (_norm(shift - centers[k])[:, 0] / 0.035) ** 2
        penalty += (
            np.sum((delta[:, 3:5] / 0.085) ** 2, axis=1) + (delta[:, 5] / 0.31) ** 2
        )

        def avoid(point, r):
            v = point - shift
            depth = np.clip((shaft * v).sum(1, keepdims=True), -0.105, length - 0.065)
            dist = _norm(v - depth * shaft)[:, 0]
            return (np.maximum(0.0, r - dist) / 0.003) ** 2

        for j, r in [(0, 0.145), (1, 0.128), (2, 0.119), (3, 0.09), (4, 0.136)]:
            penalty += avoid(xyz[k, j], r)
        # The polo extends to either side of the spine. Cover the shoulders
        # and the cap brim separately without inflating the entire trunk.
        chest = xyz[k, 2]
        right, up = rotations[k, 2, :, :2].T
        for side in (-1.0, 1.0):
            for drop, width, radius in (
                (0.019, 0.110, 0.107),
                (0.095, 0.090, 0.115),
                (0.176, 0.081, 0.103),
            ):
                penalty += avoid(chest + side * width * right - drop * up, radius)
            for w in (0.25, 0.52, 0.76):
                mid = xyz[k, 1] * w + chest * (1 - w)
                penalty += avoid(mid + side * 0.058 * right, 0.128)
            if original_center is not None:
                # Low hands during the finish can place the handle beside
                # the belt. Follow the rig's pelvis and lower spine bend.
                for blend in (0.0, 0.35, 0.68, 1.0):
                    mid = (1 - blend) * xyz[k, 0] + blend * xyz[k, 1]
                    direction = (1 - blend) * rotations[k, 0, :, 0] + blend * rotations[
                        k, 1, :, 0
                    ]
                    penalty += 2 * avoid(mid + side * 0.070 * direction, 0.116)
            brim = xyz[k, 4] + rotations[k, 4] @ np.array([side * 0.045, 0.015, 0.119])
            penalty += avoid(brim, 0.067)
        if accept_pose:
            # Include the space behind the neck occupied by longer hair.
            for drop, reach in [
                (0.045, 0.144),
                (0.115, 0.165),
                (0.176, 0.153),
                (0.225, 0.148),
            ]:
                tail = xyz[k, 4] + rotations[k, 4] @ np.array([0.0, -drop, -reach])
                penalty += avoid(tail, 0.04)
        arm = []
        for i, j in enumerate((6, 10)):
            shoulder = xyz[k, j]
            d = _norm(wrist[:, i] - shoulder)[:, 0]
            valid &= (d < _UPPER + _LOWER) & (d > _UPPER - _LOWER + 0.005)
            elbow, upper, lower = _pose(
                shoulder, wrist[:, i], rotations[k, j], delta[:, 6 + i], 1 - 2 * i
            )
            arm.append((j, upper, lower))
            for f in (0.0, 0.18, 0.36, 0.54, 0.72, 0.90, 1.0):
                penalty += avoid(shoulder * (1 - f) + elbow * f, 0.083 - 0.033 * f)
            for f in (0.1, 0.16, 0.23, 0.33, 0.48, 0.65, 0.85):
                penalty += 2 * avoid(
                    wrist[:, i] * (1 - f) + elbow * f, 0.040 + 0.008 * f
                )
            for joint, pose in ((j, upper), (j + 1, lower)):
                change = _turn(pose @ rotations[k, joint].T)
                valid &= change < 0.58
                penalty += (change / 0.35) ** 2
                for other in idx:
                    step = _turn(pose @ rotations[other, joint].T)
                    penalty += 0.32 * (step / 0.55) ** 2
        for other in idx:
            step = _turn(basis @ axes[other].T)
            before = _turn(axes[k] @ axes[other].T)
            valid &= step < max(1.67, before + 0.007)
            penalty += 0.45 * (step / 0.62) ** 2
            penalty += 0.34 * (_norm(shift - centers[other])[:, 0] / 0.085) ** 2
        # Compare consecutive rotations in the same world frame, then
        # decompose the twist in club space. Keep the unedited frame as
        # a fallback if every candidate introduces an abrupt reversal.
        for c in range(max(1, k - 1), min(len(xyz) - 1, k + 2)):
            a, b, d = [basis if j == k else axes[j] for j in (c - 1, c, c + 1)]

            def velocity(prev, nxt):
                local = Rotation.from_matrix(prev.swapaxes(-1, -2) @ nxt)
                quat = local.as_quat()
                roll = (2 * np.arctan2(quat[..., 2], quat[..., 3]) + np.pi) % (
                    2 * np.pi
                ) - np.pi
                world = Rotation.from_matrix(nxt @ prev.swapaxes(-1, -2)).as_rotvec()
                return roll, world

            u, v = velocity(a, b)
            w, x = velocity(b, d)
            roll_rev = (u * w < 0) & (np.minimum(abs(u), abs(w)) > np.deg2rad(14.95))
            mags = np.linalg.norm(v, axis=-1)
            magx = np.linalg.norm(x, axis=-1)
            reverse = (np.sum(v * x, axis=-1) < -0.499 * mags * magx) & (
                np.minimum(mags, magx) > np.deg2rad(14.95)
            )
            valid &= ~(roll_rev | reverse)
            # Keep a correction from making the head double back.
            prev, now, nxt = [
                shift + basis @ face if j == k else centers[j] + axes[j] @ face
                for j in (c - 1, c, c + 1)
            ]
            h1 = now - prev
            h2 = nxt - now
            d1 = np.linalg.norm(h1, axis=-1)
            d2 = np.linalg.norm(h2, axis=-1)
            flip = (np.sum(h1 * h2, axis=-1) < -0.46 * d1 * d2) & (
                np.minimum(d1, d2) > 0.112
            )
            valid &= ~flip
            # Suppress extra wrist jumps from a single-key adjustment.
            for hand in range(2):
                old, mid, new = [
                    wrist[:, hand] if j == k else centers[j] + axes[j] @ offsets[hand]
                    for j in (c - 1, c, c + 1)
                ]
                arrive = mid - old
                depart = new - mid
                m1 = np.linalg.norm(arrive, axis=-1)
                m2 = np.linalg.norm(depart, axis=-1)
                reversal = (np.sum(arrive * depart, axis=-1) < -0.49 * m1 * m2) & (
                    np.minimum(m1, m2) > 0.0399
                )
                penalty += 14 * reversal + 0.5 * np.sum(
                    ((depart - arrive) / 0.069) ** 2, axis=-1
                )
            penalty += 0.55 * np.sum(((h1 - h2) / 0.16) ** 2, axis=-1)
            penalty += 0.4 * ((u - w) / 0.34) ** 2 + 0.22 * np.sum(
                ((v - x) / 0.38) ** 2, axis=-1
            )
        if original_center is not None:
            valid &= _norm(shift - original_center[k])[:, 0] < 0.098
            if not valid[0]:
                penalty[0] += 100
        valid[0] = accept_pose is None
        if accept_pose:
            # Prefer small corrections. Never skip the final skin test just
            # because a capsule approximation gives a candidate a low cost.
            penalty += np.sum((delta[:, :3] / 0.012) ** 2, axis=1)
            penalty += np.sum((delta[:, 3:6] / 0.048) ** 2, axis=1)
            penalty += np.sum((delta[:, 6:] / 0.15) ** 2, axis=1)
        chosen = 0
        order = np.argsort(np.where(valid, penalty, np.inf))
        for i in order[:256] if accept_pose else order:
            if not valid[i] or i == 0:
                break
            if shift[i, 1] + np.min(head @ basis[i, 1]) >= 0.0006:
                if accept_pose:
                    proposal = rotations[k].copy()
                    for j, upper, lower in arm:
                        proposal[j : j + 3] = [upper[i], lower[i], basis[i]]
                    if not accept_pose(xyz[k, 0], proposal, shift[i], basis[i], length):
                        continue
                chosen = i
                break
        if chosen:
            centers[k] = shift[chosen]
            axes[k] = basis[chosen]
            for j, upper, lower in arm:
                rotations[k, j : j + 3] = [upper[chosen], lower[chosen], axes[k]]
