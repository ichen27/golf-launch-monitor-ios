import json
import math
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from uuid import UUID

from vision.ground_video import POSITIONS, fit, join, predict


def uid(n):
    return str(UUID(int=n))


def scan(view, height=0.95):
    tilt = {"behind": 0, "trail": 25, "lead": 58, "close": 52.38}[view]
    a = math.radians(tilt)
    x, y, z = (-1, 0, 0) if view == "behind" else (0, math.cos(a), -math.sin(a))
    return {
        "scanVersion": 1,
        "scanPosition": POSITIONS[view],
        "scanHasPair": 0,
        "scanHeightM": height,
        "scanTiltDeg": tilt,
        "scanRollDeg": 0,
        "scanGravityErrorDeg": 0,
        "scanUpX": x,
        "scanUpY": y,
        "scanUpZ": z,
    }


def video(n, view="behind"):
    return {"id": uid(n), "position": view, "features": [0.2] * 8}


def clip(n, view="behind", height=0.95):
    pose = scan(view, height)
    return {
        "id": uid(n).upper(),
        "capture": {"demo": False, "groundScan": pose},
        "mount": "portrait" if view == "behind" else "landscape",
        "viewpoint": {"behind": "trailArm", "trail": "rear", "lead": "lead"}[view],
        "upRaw": [pose["scanUp" + k] for k in "XYZ"],
        "mountChanged": False,
        "interrupted": False,
    }


class GroundVideoTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)

    def save(self, n, obj, filename="capture.json"):
        path = self.root / uid(n).upper() / filename
        path.parent.mkdir(exist_ok=True)
        path.write_text(json.dumps(obj))
        return path

    def test_native_formats_match_by_id_and_position(self):
        for view in POSITIONS:
            pose = scan(view)
            expected = [0.2] * 8 + [0.95, pose["scanTiltDeg"], 0]
            paths = []
            if view != "close":
                paths.append(self.save(1, clip(1, view)))
            if view in ("lead", "close"):
                impact = {
                    "version": 1,
                    "groundScan": pose,
                    "downTiltDegrees": pose["scanTiltDeg"],
                    "rollDegrees": 0,
                    "estimates": {"ballMPH": 165},
                }
                if view == "close":
                    impact.update(close=True, cameraModel="horizontalClose")
                paths.append(self.save(2, impact))
                review = clip(3, "lead")
                del review["viewpoint"]
                review.update(
                    impactPosition="Lead side"
                    if view == "lead"
                    else "Trail-side impact",
                    upRaw=[pose["scanUp" + k] for k in "XYZ"],
                )
                review["capture"]["groundScan"] = pose
                paths.append(self.save(3, review))
            if view != "behind":
                shot = {
                    "id": uid(4),
                    "capture": {"demo": False, "groundScan": pose},
                    "calibration": {"up": [pose["scanUp" + k] for k in "XYZ"]},
                }
                if view != "trail":
                    shot["impactCamera"] = "lead" if view == "lead" else "closeTrail"
                paths.append(self.save(4, shot, "shot.json"))
            videos = [video(UUID(path.parent.name).int, view) for path in paths]
            rows = join(videos, reversed(paths), position=view)
            self.assertEqual([r["features"] for r in rows], [expected] * len(videos))

    def test_preserve_coverage_and_ignore_outcomes(self):
        first = clip(10) | {"reference": {"strike": True}, "club": "driver"}
        paths = [
            self.save(10, first),
            self.save(11, clip(11) | {"capture": {"demo": False}}),
        ]
        videos = [
            {"id": uid(10), "features": [0.2] * 8, "verdict": "likelyHit"},
            video(11),
            {"id": uid(12)},
            video(13),
        ]
        rows = join(videos, paths, position="behind")
        self.assertEqual(
            [r["status"] for r in rows],
            ["paired", "missing_scan", "missing_video", "missing_sidecar"],
        )
        self.assertEqual([r["features"] for r in rows[1:]], [None] * 3)
        self.save(10, first | {"reference": {"strike": False}, "club": "other"})
        self.assertEqual(rows, join(videos, paths, position="behind"))
        with self.assertRaises(ValueError):
            join(videos, paths * 2, position="behind")
        with self.assertRaises(ValueError):
            join(videos * 2, paths, position="behind")
        with self.assertRaises(ValueError):
            join(videos, paths, position="trail")

    def test_fail_closed_on_wrong_capture_and_invalid_geometry(self):
        source = clip(1)
        poses = [
            {"scanHeightM": -1},
            {"scanVersion": True},
            {"scanPosition": 1},
            {"scanHeightM": math.nan},
            {"scanTiltDeg": 1},
            {"scanRollDeg": 2},
            {"scanUpX": 0.99},
            {"scanUpY": "0"},
            {"scanGravityErrorDeg": 2},
            {"scanGravityErrorDeg": 1.2},
            {"rawWorldX": 1},
            {"scanHasPair": 3},
        ]
        invalid = [
            {"id": uid(2)},
            {"mountChanged": True},
            {"interrupted": True},
            {"capture": source["capture"] | {"demo": True}},
            {"capture": source["capture"] | {"mountChanged": True}},
            {"mount": "landscape"},
            {"continuous": {"lastProgressBeforeMountChange": 0}},
            {"upRaw": [0, 0, 0]},
            {"upRaw": [-0.996, 0, -0.09]},
            {"viewpoint": "lead"},
        ]
        invalid += [
            {"capture": {"demo": False, "groundScan": scan("behind") | p}}
            for p in poses
        ]
        for change in invalid:
            with self.subTest(change=change):
                path = self.save(1, source | change)
                self.assertIsNone(
                    join([video(1)], [path], position="behind")[0]["features"]
                )
        for features in [[None] * 8, [1] * 7, [False] * 8, [math.inf] * 8]:
            r = join(
                [video(1) | {"features": features}],
                [self.save(1, source)],
                position="behind",
            )
            self.assertIsNone(r[0]["features"])

    def test_fit_separate_training_keys_and_missing_fallback(self):
        videos = [video(i) for i in range(4)]
        paths = [self.save(i, clip(i, height=0.8 + 0.2 * i)) for i in range(3)]
        labels = [
            {"id": uid(i), "split": "train", "strike": v}
            for i, v in enumerate([False, True, None, True])
        ]
        rows = join(videos, paths, position="behind")
        model, counts = fit(rows, reversed(labels), position="behind")
        self.assertEqual(counts, {"total": 4, "fitted": 2, "unavailable": 2})
        self.assertEqual(len(model["weights"]), 11)
        self.assertGreater(predict(model, rows[1]), predict(model, rows[0]))
        self.assertIsNone(predict(model, rows[-1]))
        with self.assertRaises(ValueError):
            predict(model, rows[0] | {"position": "lead"})
        for change in [
            {"id": uid(3)},
            {"split": "test"},
            {"strike": 1},
            {"strike": True},
        ]:
            with self.assertRaises(ValueError):
                fit(rows, [labels[0] | change, *labels[1:]], position="behind")

    def test_cli_prediction_uses_uuid_folders_and_preserves_unpaired_rows(self):
        paths = [self.save(i, clip(i)) for i in (1, 2)]
        v = self.root / "video.jsonl"
        v.write_text("\n".join(json.dumps(video(i)) for i in (1, 2, 3)))
        s = self.root / "paths.txt"
        s.write_text("\n".join(str(p.relative_to(self.root)) for p in paths))
        labels = self.root / "train.jsonl"
        labels.write_text(
            "\n".join(
                json.dumps({"id": uid(i), "strike": i == 1, "split": "train"})
                for i in (1, 2, 3)
            )
        )
        model = self.root / "research.json"
        cmd = [sys.executable, "-m", "vision.ground_video", "behind", v, s]
        audit = json.loads(subprocess.check_output(cmd))
        self.assertEqual(
            audit, {"total": 3, "status": {"paired": 2, "missing_sidecar": 1}}
        )
        subprocess.check_output([*cmd, "--train", labels, "--output", model])
        output = subprocess.check_output([*cmd, "--model", model])
        scores = [json.loads(s)["score"] for s in output.splitlines()]
        self.assertEqual(scores, [0.5, 0.5, None])
