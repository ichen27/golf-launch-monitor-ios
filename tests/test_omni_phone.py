import json
import shutil
import subprocess
import sys
import unittest
from dataclasses import asdict
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from vision.omni_phone import PhoneCamera, PhoneProfile, h264_roundtrip, process_folder


def clean(**overrides):
    return PhoneProfile(
        **dict(
            dict(
                width=96,
                height=54,
                focal_px=60,
                readout_s=0,
                samples=1,
                k1=0,
                blur_sigma_px=0,
                rgb_gain=(1, 1, 1),
                shot_sigma=0,
                read_sigma=0,
            ),
            **overrides,
        )
    )


class TestPhone(unittest.TestCase):
    def setUp(self):
        self.flat = np.full((54, 96, 3), 120, np.uint8)

    @unittest.skipUnless(find_spec("cv2"), "OpenCV unavailable")
    def test_geometry(self):
        for k in (-0.08, 0.1):
            c = PhoneCamera(clean(k1=k, gamma=1))
            pts = np.array([[10, 9], [47.5, 26.5], [79, 42]])
            mapped = c.map_points(pts)
            np.testing.assert_allclose(mapped[1], pts[1])
            for x, y in pts[[0, 2]].astype(int):
                dot = np.zeros_like(self.flat)
                dot[y, x] = 255
                intensity = c.frame([dot])[:, :, 0]
                yy, xx = np.indices(intensity.shape)
                observed = (
                    np.array([(xx * intensity).sum(), (yy * intensity).sum()])
                    / intensity.sum()
                )
                np.testing.assert_allclose(c.map_points([x, y]), observed, atol=0.23)
        with self.assertRaises(ValueError):
            PhoneCamera(clean(k1=-1))

    def test_moving_bar(self):
        for axis in ("x", "y"):
            c = PhoneCamera(clean(readout_s=0.0025, samples=8, scan_axis=axis, gamma=1))

            def render(offset):
                image = np.zeros_like(self.flat)
                pos = round(26 + 10000 * offset)
                if axis == "y":
                    image[:, pos] = 255
                else:
                    image[pos, :] = 255
                return image

            images = [render(t) for t in c.offsets]
            result = c.frame(iter(images))[:, :, 0]
            if axis == "x":
                result = result.T
            self.assertGreater(np.count_nonzero(result[0]), 1)
            self.assertGreater(int(result[-1].argmax()) - int(result[0].argmax()), 20)
            reverse = PhoneCamera(
                clean(readout_s=-0.0025, samples=8, scan_axis=axis, gamma=1)
            )
            np.testing.assert_array_equal(
                reverse.frame(images)[:, :, 0],
                np.flip(c.frame(images)[:, :, 0], axis=int(axis == "x")),
            )

    @unittest.skipUnless(find_spec("cv2"), "OpenCV unavailable")
    def test_response(self):
        np.testing.assert_array_equal(
            PhoneCamera(clean()).frame([self.flat]), self.flat
        )
        c = PhoneCamera(clean(samples=2, gamma=2, rgb_gain=(1, 0.5, 0.125)))
        pixel = c.frame([np.zeros_like(self.flat), np.full_like(self.flat, 255)])[0, 0]
        np.testing.assert_allclose(pixel, [180, 128, 64], atol=1)
        bright = np.zeros_like(self.flat)
        bright[13, 41] = 255
        blurred = PhoneCamera(clean(blur_sigma_px=1)).frame([bright])
        self.assertTrue(0 < blurred[13, 42, 0] < blurred[13, 41, 0] < 255)

    def test_noise(self):
        p = clean(shot_sigma=0.03, read_sigma=0.001)
        c = PhoneCamera(p, seed=3)
        first = c.frame([self.flat])
        self.assertGreater(first.std(), 1)
        np.testing.assert_array_equal(first, PhoneCamera(p, seed=3).frame([self.flat]))
        self.assertFalse(np.array_equal(first, c.frame([self.flat])))

    def test_profile(self):
        row = dict(
            split="dev",
            capture=dict(width=1920, height=1080, fps=240, iso=200, exposure=0.001),
            calibration=dict(focal=675, k1=0, readout=0),
        )
        p = PhoneProfile.from_observations([row], width=1280, height=720)
        self.assertEqual(p.focal_px, 900)
        self.assertEqual(p.iso, 200)
        self.assertIn("metadata", p.sources()["exposure_s"])
        self.assertIn("illustrative", p.sources()["readout_s"])
        for split in ("test", "blind", "train", "holdout"):
            with self.assertRaises(ValueError):
                PhoneProfile.from_observations(
                    [dict(row, split=split)], width=1280, height=720
                )

    def test_invalid(self):
        c = PhoneCamera(clean())
        for images in ([], [self.flat] * 2, [self.flat.astype(float)], [self.flat[:3]]):
            with self.assertRaises(ValueError):
                c.frame(images)
        with self.assertRaises(ValueError):
            h264_roundtrip(self.flat[None, :, :95])
        with self.assertRaises(ValueError):
            PhoneCamera(clean(readout_s=0.003))

    @unittest.skipUnless(shutil.which("ffmpeg"), "ffmpeg unavailable")
    def test_codec(self):
        clip = np.stack([np.full_like(self.flat, x) for x in [20, 125, 232, 72]])
        clip[:, :20, :, 0] = 235
        decoded = h264_roundtrip(clip)
        self.assertEqual(decoded.shape, clip.shape)
        self.assertEqual(decoded.dtype, np.uint8)
        self.assertLess(abs(decoded.astype(float) - clip).mean(), 4)

    @unittest.skipUnless(
        find_spec("cv2") and shutil.which("ffmpeg") and shutil.which("ffprobe"),
        "vision or codec tools unavailable",
    )
    def test_folder_cli(self):
        import cv2

        with TemporaryDirectory() as tmp:
            source = Path(tmp)
            target = source / "result"
            p = clean(width=960, height=540, focal_px=677, samples=2, k1=-0.01)
            plan = dict(
                phone=asdict(p),
                camera=dict(width=960, height=540, focal=677),
                scene=dict(seed=177),
                frames=[[], []],
                samples=2,
            )
            (source / "plan.json").write_text(json.dumps(plan))
            answers = source / "answers.json"
            answers.write_text(json.dumps(dict(ball=[[32, 73]])))
            with self.assertRaises(ValueError):
                process_folder(source, target, frames=2)
            for i in range(2):
                for j in range(2):
                    image = np.full(
                        (540, 960, 3), [20, 40, 120 + 80 * i + 20 * j], np.uint8
                    )
                    self.assertTrue(
                        cv2.imwrite(str(source / f"sharp-{i:03d}-{j:02d}.png"), image)
                    )
            result = subprocess.run(
                [
                    sys.executable,
                    "-B",
                    "-m",
                    "vision.omni_phone",
                    str(source),
                    str(target),
                    "--frames",
                    "2",
                    "--answers",
                    str(answers),
                ],
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            report = json.loads((target / "quality.json").read_text())
            self.assertEqual(report, json.loads(result.stdout))
            self.assertEqual(report["stream"]["nb_frames"], "2")
            self.assertEqual(report["stream"]["profile"], "High")
            self.assertTrue((target / "blind.mp4").is_file())
            decoded = np.load(target / "decoded.npy", allow_pickle=False)
            self.assertEqual(decoded.shape, (2, 540, 960, 3))
            np.testing.assert_allclose(
                decoded[:, 50, 50, :], [[130, 40, 20], [210, 40, 20]], atol=5
            )
            points = json.loads((target / "mapped_answers.json").read_text())
            np.testing.assert_allclose(
                points["ball"], PhoneCamera(p).map_points([[32, 73]])
            )
            with self.assertRaises(FileExistsError):
                process_folder(source, target, frames=2)
            (source / "sharp-000-08.png").touch()
            with self.assertRaises(ValueError):
                process_folder(source, target, frames=2)
