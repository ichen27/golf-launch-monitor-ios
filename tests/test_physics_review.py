import json
import tempfile
import unittest
from pathlib import Path

from vision.physics_review import flight_keys, validate


class ReviewTests(unittest.TestCase):
    def test_follow_ends_at_the_actual_stop(self):
        self.assertEqual(
            flight_keys(dict(positions_m=[None] * 342, impact=324)),
            [324, 332, 340, 341],
        )
        self.assertEqual(
            flight_keys(dict(positions_m=[None] * 341, impact=324)), [324, 332, 340]
        )

    def test_reject_missing_subframe_or_another_rig(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            frames = root / "Fairway-Detail"
            frames.mkdir()
            keys = [324, 324.5, 325]
            group = dict(venue="Fairway", views=["Detail"], ticks=keys)
            info = dict(
                rig_id="iron",
                renderer="PathTracing",
                probe=False,
                spp=12,
                fps=30,
                scenes=[group],
            )
            (root / "complete.json").write_text(json.dumps(info))
            for name in ("324.png", "325.png"):
                (frames / name).touch()
            args = (["Fairway"], ["Detail"], keys)
            with self.assertRaisesRegex(ValueError, "Incomplete"):
                validate(root, "iron", *args)
            (frames / "324.500.png").touch()
            validate(root, "iron", *args)
            with self.assertRaisesRegex(ValueError, "rig"):
                validate(root, "wrong", *args)
