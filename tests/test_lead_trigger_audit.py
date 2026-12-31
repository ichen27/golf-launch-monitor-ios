import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np

from vision import lead_trigger_audit as audit


class LeadTriggerAuditTests(unittest.TestCase):
    def test_only_selected_videos_reach_both_seed_modes(self):
        clip = dict(
            camera=dict(focal=360.0, roll_deg=2.0, pitch_deg=40.0),
            id="s01_1",
            stationary=False,
            venue="Range",
            ball_color="blue",
            light="dim",
            sha256="a" * 64,
        )
        rows = [
            ("play", Path("play.mp4"), clip),
            ("control", Path("control.mp4"), dict(clip, stationary=True)),
            ("excluded", Path("excluded.mp4"), dict(clip, id="s01_3")),
        ]
        played = dict(
            bursts=1, before=18, after=24, departure_tick=-1, rest=[329, 280, 10]
        )
        missing = dict(bursts=0)
        with (
            patch.object(
                audit.lead,
                "inventory",
                return_value=(rows, [], {"render_sha256": "render"}),
            ),
            patch.object(audit.lead, "address", return_value=np.zeros(3)),
            patch.object(audit, "project", return_value=[330.2, 278.9, 10]),
            patch.object(audit, "digest", return_value="binary"),
            patch.object(audit, "decode", return_value=b"raw") as decode,
            patch.object(
                audit, "replay", side_effect=[missing, played, missing, missing]
            ) as replay,
        ):
            result = audit.audit(Path("."), Path("probe"), "train")
        self.assertEqual(
            [c.args[0].name for c in decode.call_args_list], ["play.mp4", "control.mp4"]
        )
        self.assertEqual(
            [c.args[-1] for c in replay.call_args_list], [(320, 270), (330, 279)] * 2
        )
        self.assertEqual(result["clips"][0]["centered"]["distinct_source_ticks"], 36)
        self.assertEqual(result["summary"]["default"]["triggered"], 0)
        self.assertEqual(result["summary"]["centered"]["window_available"], 1)
        self.assertEqual(result["summary"]["default"]["stationary"], 1)

    def test_partial_windows_and_control_triggers_count_separately(self):
        incomplete = dict(bursts=1, before=12, after=23, departure_tick=2)
        rows = [
            dict(stationary=False, default=incomplete),
            dict(stationary=False, default=dict(bursts=0)),
            dict(stationary=True, default=dict(bursts=2)),
        ]
        summary = audit.summarize(rows, "default")
        self.assertEqual(summary["moving"], 2)
        self.assertEqual(summary["triggered"], 1)
        self.assertEqual(summary["false_triggers"], 1)
        self.assertEqual(summary["window_available"], 0)
        self.assertEqual(summary["within_one_tick"], 0)

    def test_changed_luma_cannot_enter_trigger(self):
        clip = dict(
            chroma_format="bt601-full-centered-420",
            sha256="render",
            decoded_luma_sha256="incorrect",
        )
        with (
            patch.object(audit, "SHAPE", (1, 2, 2)),
            patch.object(audit, "digest", return_value="render"),
            patch.object(audit, "ffmpeg", return_value=bytes(6)),
            self.assertRaisesRegex(ValueError, "luma"),
        ):
            audit.decode(Path("clip.mp4"), clip)
