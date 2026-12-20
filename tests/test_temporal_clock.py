"""Controlled moving disks, hides and transients with known subframe timings."""

import json
import unittest

import numpy as np

from vision.temporal_clock import Audio, estimate


def movie(contact=20.25, hidden=(), velocity=(14, -7), club=True, ball=True, start=0):
    y, x = np.ogrid[:192, :192]
    pixels = np.empty((40, 192, 192, 3), dtype=np.uint8)
    pixels[...] = [31, 91, 50]
    for i, frame in enumerate(pixels):
        d = max(0, i - contact)
        cx = 96 + velocity[0] * d
        cy = 96 + velocity[1] * d
        if ball and i >= start and i not in hidden:
            frame[(x - cx) ** 2 + (y - cy) ** 2 <= 6**2] = [244, 220, 49]
        if club:
            edge = round(90 + (i - contact) * 14)
            frame[(x >= edge - 20) & (x < edge) & (abs(y - 96) <= 11)] = [19, 20, 24]
    return pixels


def waveform(*stamps, offset=0, sync=0.0001):
    rate = 48000
    wave = np.random.default_rng(123).normal(0, 0.002, rate)
    latency = 0.003
    propagation = 0.0065
    for stamp in stamps:
        t = round((stamp / 240 + latency + propagation) * rate)
        wave[t : t + 10] += np.linspace(0.85, 0.01, 10)
    return Audio(wave, rate, offset, latency, propagation, sync)


class TestClock(unittest.TestCase):
    def test_hidden_impact_uses_outgoing_and_approach_not_trigger(self):
        pixels = movie(hidden=range(17, 23))
        for trigger in (20, 21, 26):
            result = estimate(pixels, trigger, address=(95, 97))
            json.dumps(result, allow_nan=False)
            self.assertTrue(result["accepted"], result)
            self.assertEqual(result["last_visible"], 16)
            self.assertEqual(result["mode"], "trajectory")
            self.assertEqual(result["n_outbound"], 3)
            self.assertAlmostEqual(result["visual"], 20.25, delta=0.2)
            self.assertAlmostEqual(result["club"], 20.25, delta=0.5)
            self.assertAlmostEqual(result["club_px_per_frame"], 14, delta=1)
            self.assertAlmostEqual(result["frame"], 20.25, delta=0.25)
            self.assertGreater(result["uncertainty"], 0)
            self.assertLess(result["uncertainty"], 1)
            self.assertIsNone(result["audio"])

    def test_long_cover_needs_three_points_or_independent_support(self):
        cover = range(4, 21)
        slow = movie(hidden=cover, club=False)
        self.assertAlmostEqual(estimate(slow, 26)["frame"], 20.25, delta=0.3)
        fast = movie(hidden=cover, club=False, velocity=(38, 0))
        self.assertEqual(estimate(fast, 26)["reason"], "uncorroborated_cover")
        self.assertAlmostEqual(
            estimate(fast, 26, audio=waveform(20.25))["frame"], 20.25, delta=0.1
        )

    def test_stale_launch_cannot_justify_a_late_trigger(self):
        result = estimate(movie(), 39)
        self.assertEqual(result["reason"], "stale_motion")
        self.assertIsNone(result["frame"])

    def test_delayed_reveal_can_recover_a_supported_launch(self):
        frames = movie()
        frames[25:37, 75:118, 64:123] = [25, 25, 25]
        result = estimate(frames, 39)
        self.assertTrue(result["accepted"], result)
        self.assertEqual(result["n_outbound"], 3)
        self.assertAlmostEqual(result["frame"], 20.25, delta=0.25)

    def test_isolated_onset_has_delay_propagation_and_clock_corrections(self):
        frames = movie()
        times = np.arange(len(frames)) / 240 + 12.5
        hit = estimate(frames, 23, times=times, audio=waveform(20.25, offset=12.5))
        self.assertTrue(hit["accepted"])
        self.assertAlmostEqual(hit["audio"], 20.25, delta=0.01)
        self.assertGreater(hit["audio_snr_db"], 16)
        self.assertLess(hit["uncertainty"], estimate(frames, 23)["uncertainty"])

    def test_low_snr_multiple_events_or_large_sync_error_ignore_audio(self):
        frames = movie()
        expected = estimate(frames, 25)
        for clip in [waveform(), waveform(20.25, 22.25), waveform(20.25, sync=0.01)]:
            self.assertEqual(estimate(frames, 25, audio=clip), expected)

    def test_disputed_audio_cannot_force_timing(self):
        hit = estimate(movie(), 24, audio=waveform(22.5))
        self.assertEqual(hit["conflicts"], ["audio"])
        self.assertIsNone(hit["frame"])
        self.assertFalse(hit["accepted"])

    def test_one_outgoing_frame_requires_independent_support(self):
        isolated = movie(velocity=(87, 0), club=False)
        miss = estimate(isolated, 24)
        self.assertEqual(miss["reason"], "uncorroborated_bracket")
        self.assertIsNone(miss["frame"])
        sound = estimate(isolated, 24, audio=waveform(20.25))
        head = estimate(movie(velocity=(87, 0)), 24)
        for hit in [sound, head]:
            self.assertEqual(hit["mode"], "bracket")
            self.assertTrue(hit["accepted"])
            self.assertEqual(hit["n_outbound"], 1)
            self.assertAlmostEqual(hit["frame"], 20.25, delta=0.5)

    def test_contact_requires_rest_and_observed_motion(self):
        for frames in [
            movie(ball=False),
            movie(velocity=(0, 0)),
            movie(hidden=range(17, 40)),
            movie(start=21),
        ]:
            result = estimate(frames, 24, audio=waveform(20.25))
            self.assertFalse(result["accepted"])
            self.assertIsNone(result["frame"])
        self.assertEqual(estimate(movie(), 24, address=(60, 50))["reason"], "no_lock")

    def test_timestamp_gap_interpolation_and_large_gap_veto(self):
        frames = movie()
        for skip in ([20], [19, 20]):
            keep = np.delete(np.arange(len(frames)), skip)
            result = estimate(frames[keep], 22, times=keep / 240, audio=waveform(20.25))
            if len(skip) == 1:
                self.assertAlmostEqual(result["frame"], 19.625, delta=0.03)
            else:
                self.assertIsNone(result["frame"])
                self.assertFalse(result["accepted"])

    def test_trigger_in_one_swing_cannot_recover_another(self):
        two = np.concatenate((movie(), movie(velocity=(0, 0)), movie(contact=16.3)))
        self.assertAlmostEqual(estimate(two, 24)["frame"], 20.25, delta=0.25)
        self.assertFalse(estimate(two, 64)["accepted"])
        self.assertAlmostEqual(estimate(two, 101)["frame"], 96.3, delta=0.25)

    def test_texture_and_ball_moving_together_are_not_flight(self):
        frames = movie(club=False, velocity=(0, 0))
        texture = np.random.default_rng(2).integers(10, 170, (192, 192), dtype=np.uint8)
        for i, frame in enumerate(frames):
            frame[..., 1] = np.where(frame[..., 0] == 31, texture, frame[..., 1])
            frame[:] = np.roll(frame, max(0, i - 20) * 14, axis=1)
        hit = estimate(frames, 24)
        self.assertEqual(hit["reason"], "unstable_background")
        self.assertFalse(hit["accepted"])

    def test_input_contract_and_cold_start(self):
        frames = movie()
        self.assertFalse(estimate(frames, 0)["accepted"])
        for bad in [frames[:, :, 1:], frames.astype(float)]:
            with self.assertRaises(ValueError):
                estimate(bad, 24)
        for bad in (
            dict(times=[0] * 40),
            dict(times=[0]),
            dict(fps=0),
            dict(address=(5, np.nan)),
        ):
            with self.assertRaises(ValueError):
                estimate(frames, 24, **bad)
        for bad in (-1, 40, 22.7, True):
            with self.assertRaises(ValueError):
                estimate(frames, bad)


if __name__ == "__main__":
    unittest.main()
