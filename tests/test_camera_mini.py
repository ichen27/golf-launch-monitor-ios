import io
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from ci import camera_mini as mini

SHA = "a" * 40
OLD = "b" * 40
BRANCH = "refs/heads/feat/camera"
PASSED = "Camera tests passed: 37\n"


class AdmissionTests(unittest.TestCase):
    def admit(
        self,
        source=BRANCH,
        sha=SHA,
        ref=BRANCH,
        remote="origin",
        url=mini.ORIGIN,
        event="commit: camera tests",
    ):
        return mini.admission(remote, url, [f"{source} {sha} {ref} {OLD}"], SHA, event)

    def test_local_commit_from_branch_or_head(self):
        self.assertEqual(self.admit(), (SHA, BRANCH))
        self.assertEqual(
            self.admit(source="HEAD", event="commit (amend): fix"), (SHA, BRANCH)
        )

    def test_rejected_pushes(self):
        for case in (
            {"remote": "upstream"},
            {"url": "https://github.com/fork/project.git"},
            {"source": "(delete)", "sha": "0" * 40},
            {"source": "refs/tags/v1"},
            {"ref": "refs/tags/v1"},
            {"ref": "refs/heads/main"},
            {"sha": "c" * 40},
            {"event": "checkout: moving from main to unrelated"},
        ):
            with self.subTest(case=case):
                self.assertIsNone(self.admit(**case))

    def test_a_clean_exit_requires_actual_test_results(self):
        for code, log, expected in (
            (65, PASSED, "failure"),
            (130, PASSED, "error"),
            (0, "TEST SUCCEEDED", "error"),
            (0, "Camera tests passed: 36\n", "error"),
            (0, PASSED, "success"),
        ):
            with self.subTest(code=code, log=log):
                self.assertEqual(mini.result(code, log)[0], expected)


class PushTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(mini, "STATE", self.root))
        self.enterContext(patch.object(mini, "PENDING", self.root / "pending"))
        self.enterContext(
            patch.object(mini, "output", side_effect=[SHA, "commit: setup"])
        )
        self.enterContext(
            patch.object(mini.sys, "stdin", io.StringIO(f"HEAD {SHA} {BRANCH} {OLD}"))
        )
        self.spawn = self.enterContext(patch.object(mini.subprocess, "Popen"))

    def test_hook_starts_an_isolated_worker_and_releases_push_streams(self):
        with patch.object(mini.subprocess, "run", return_value=Mock(returncode=0)):
            mini.submit("origin", mini.ORIGIN)
        self.assertEqual((mini.PENDING / f"{SHA}.request").read_text(), BRANCH)
        self.spawn.assert_called_once()
        args, options = self.spawn.call_args
        self.assertEqual(
            args[0][1:], ["-I", str(self.root / "camera_mini.py"), "drain"]
        )
        self.assertTrue(options["start_new_session"])
        self.assertEqual(options["cwd"], self.root)
        self.assertEqual(set(options["env"]), {"PATH", "HOME", "LANG"})
        self.assertEqual(options["stdin"], mini.subprocess.DEVNULL)
        self.assertEqual(options["stdout"].name, str(self.root / "controller.log"))
        self.assertIs(options["stderr"], options["stdout"])

    def test_older_branch_does_not_start_a_worker(self):
        with patch.object(mini.subprocess, "run", return_value=Mock(returncode=1)):
            mini.submit("origin", mini.ORIGIN)
        self.spawn.assert_not_called()
        self.assertFalse(mini.PENDING.exists())


class ControllerTests(unittest.TestCase):
    def setUp(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(mini, "STATE", root))
        self.ticket = root / f"{SHA}.request"
        self.ticket.write_text(BRANCH)
        self.log = root / f"{SHA}.log"
        self.active = {}
        self.head = self.enterContext(
            patch.object(mini, "remote_head", return_value=SHA)
        )
        self.start = self.enterContext(patch.object(mini, "start"))
        self.publish = self.enterContext(patch.object(mini, "publish"))
        self.cleanup = self.enterContext(patch.object(mini, "cleanup"))
        self.proc = Mock(returncode=0)
        self.proc.poll.return_value = 0
        self.start.return_value = self.proc

    def tick(self):
        mini.tick({}, self.ticket, self.active)

    def test_no_execution_before_remote_confirms_push(self):
        self.head.return_value = OLD
        self.tick()
        self.head.assert_called_once_with(BRANCH)
        self.start.assert_not_called()
        self.publish.assert_not_called()

    def test_remote_confirmation_must_beat_hosted_fallback(self):
        created = self.ticket.stat().st_mtime
        with patch.object(mini.time, "time", side_effect=[created, created + 31]):
            self.tick()
        self.assertFalse(self.ticket.exists())
        self.start.assert_not_called()
        self.publish.assert_not_called()

    def test_superseded_runner_is_stopped(self):
        self.tick()
        self.proc.poll.return_value = None
        self.head.return_value = OLD
        self.tick()
        self.proc.terminate.assert_called_once_with()

    def test_publishes_success_and_cleans_up(self):
        self.tick()
        self.log.write_text(PASSED)
        self.tick()
        self.assertEqual(
            [c.args[:2] for c in self.publish.call_args_list],
            [(SHA, "pending"), (SHA, "success")],
        )
        self.cleanup.assert_called_once_with(SHA)
        self.assertFalse(self.ticket.exists())
        self.assertFalse(self.active)

    def test_failed_publication_retries_only_the_saved_result(self):
        self.tick()
        self.log.write_text(PASSED)
        self.publish.side_effect = [OSError("offline"), None]
        with self.assertRaises(OSError):
            self.tick()
        self.log.unlink()
        self.tick()
        self.start.assert_called_once()
        self.assertEqual(self.publish.call_args.args[:2], (SHA, "success"))
        self.assertFalse(self.ticket.exists())
        self.assertFalse(self.ticket.with_suffix(".result").exists())
