"""Device and simulator builds require their own Unity export."""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path


class PlayerBuildTests(unittest.TestCase):
    def test_missing_player_stops_build_even_with_legacy_override(self):
        root = Path(__file__).resolve().parents[1]
        for platform, target in [("iphoneos", "ios"), ("iphonesimulator", "sim")]:
            with (
                self.subTest(platform=platform),
                tempfile.TemporaryDirectory() as output,
            ):
                result = subprocess.run(
                    ["bash", str(root / "iOS/Tools/embed-golf.sh")],
                    env={
                        **os.environ,
                        "PLATFORM_NAME": platform,
                        "TARGET_BUILD_DIR": output,
                        "WRAPPER_NAME": "SwingScope.app",
                        "GOLF_SIMULATOR_DIR": output,
                        "GOLF_PLAYER_DIR": output,
                        "SWINGSCOPE_WEB_ONLY": "YES",
                    },
                    capture_output=True,
                    text=True,
                )
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(f"build-golf.sh {target}", result.stderr)
