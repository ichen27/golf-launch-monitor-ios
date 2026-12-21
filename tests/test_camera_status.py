import unittest
from unittest.mock import call, patch

from ci import camera_status as camera


def record(state, owner="ichen27", context="Camera / Mini"):
    return {"state": state, "creator": {"login": owner}, "context": context}


class CameraStatusTests(unittest.TestCase):
    def setUp(self):
        self.read = self.enterContext(patch.object(camera, "read"))
        self.enterContext(
            patch.object(camera.subprocess, "check_output", return_value="tree\n")
        )
        self.clock = self.enterContext(patch.object(camera.time, "monotonic"))
        self.clock.return_value = 0
        self.enterContext(patch.object(camera.time, "sleep", self.advance))

    def advance(self, duration):
        self.clock.return_value += duration

    def test_waits_for_owner_result_on_exact_head(self):
        self.read.side_effect = [
            [record("success", owner="other"), record("success", context="test")],
            [record("pending"), record("success")],
            [record("success")],
            {"tree": {"sha": "tree"}},
        ]
        self.assertTrue(camera.local_pass("head", "pull_request"))
        self.assertEqual(
            self.read.call_args_list,
            [call("commits/head/statuses?per_page=100")] * 3
            + [call("git/commits/head")],
        )

    def test_pr_merge_with_different_content_needs_hosted_validation(self):
        self.read.side_effect = [[record("success")], {"tree": {"sha": "other"}}]
        self.assertFalse(camera.local_pass("head", "pull_request"))

    def test_no_admission_falls_back(self):
        self.read.return_value = []
        self.assertFalse(camera.local_pass("head", "pull_request"))
        self.assertEqual(self.clock.return_value, 60)

    def test_failed_or_disappearing_status_never_falls_back(self):
        for final in ([record("failure"), record("success")], [record("error")], []):
            with self.subTest(final=final):
                self.read.side_effect = [[record("pending")], final]
                with self.assertRaisesRegex(SystemExit, "failed or lost"):
                    camera.local_pass("head", "pull_request")

    def test_bounded_pending(self):
        self.read.return_value = [record("pending")]
        with self.assertRaisesRegex(SystemExit, "timed out"):
            camera.local_pass("head", "pull_request")
        self.assertEqual(self.clock.return_value, 40 * 60)

    def test_merge_reuses_only_matching_second_parent_success(self):
        merge = {"parents": [{"sha": "base"}, {"sha": "head"}], "tree": {"sha": "a"}}
        self.read.side_effect = [merge, {"tree": {"sha": "a"}}, [record("success")]]
        self.assertTrue(camera.local_pass("merge", "push"))
        self.assertEqual(
            self.read.call_args_list,
            [
                call("git/commits/merge"),
                call("git/commits/head"),
                call("commits/head/statuses?per_page=100"),
            ],
        )
        self.read.side_effect = [merge, {"tree": {"sha": "b"}}]
        self.assertFalse(camera.local_pass("merge", "push"))
        self.read.side_effect = [merge, {"tree": {"sha": "a"}}, [record("pending")]]
        self.assertFalse(camera.local_pass("merge", "push"))
        self.read.side_effect = [{"parents": [{"sha": "base"}]}]
        self.assertFalse(camera.local_pass("squash", "push"))

    def test_manual_run_always_hosted(self):
        self.assertFalse(camera.local_pass("head", "workflow_dispatch"))
        self.read.assert_not_called()
