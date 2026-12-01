"""Fake-safe checks of the H-GIT-REAL script's interlocks; every process, kill and wait is mocked."""

import contextlib
import importlib.util
import io
import json
from pathlib import Path
import signal
import sys
import unittest
from unittest import mock

sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("h_git_real", Path(__file__).with_name("h-git-real.py"))
script = importlib.util.module_from_spec(spec)
spec.loader.exec_module(script)

HOST, CWD, URL = "/not/a/real/host", "/not/a/real/clone", "git@example.invalid:owner/scratch.git"
ARGS = ["h-git-real.py", "--host", HOST, "--cwd", CWD, "--remote-url", URL,
        "--branch", "h-git-real/scratch", "--base", "main"]
EXECUTE = ARGS + ["--execute", "--approval-reference", "fake-test-approval"]
CLEAN = {"branch": "h-git-real/scratch", "total": 0, "remote": "origin", "defaultBranch": "main",
         "aheadOfDefault": 1, "ahead": 1, "headPushed": False}
PUSHED = {**CLEAN, "upstream": "origin/h-git-real/scratch", "ahead": 0, "headPushed": True}
PR_URL = "https://example.invalid/owner/scratch/pull/1"


class Fake:
    """Answers each command the script runs; `answers[key]` replaces one answer, where the key is
    the git subcommand words or the api method name. Records every argv."""

    def __init__(self, **answers):
        self.argvs = []
        self.diff_reads = 0
        self.answers = {
            "remote": (0, "origin\n", ""),
            "remote get-url --all -- origin": (0, URL + "\n", ""),
            "remote get-url --push --all -- origin": (0, URL + "\n", ""),
            "config --bool --get remote.origin.mirror": (1, "", ""),
            "rev-parse HEAD": (0, "0123abc\n", ""),
            "status": (0, json.dumps({"running": True, "namespace": "dev"}), ""),
            "git.push": (0, "{}", ""),
            "git.prCreate": (0, json.dumps({"url": PR_URL}), ""),
            "git.prStatus": (0, json.dumps({"pr": {"number": 1, "title": "t", "url": PR_URL, "state": "open"}}), ""),
            **answers,
        }

    def __call__(self, argv):
        self.argvs.append(argv)
        if argv[0] == script.GIT:
            key = " ".join(argv[3:])
        elif argv[3:4] == ["api"]:
            key = argv[5]
        else:
            key = argv[3]
        if key == "git.diffIndex":
            self.diff_reads += 1
            default = (0, json.dumps(CLEAN if self.diff_reads == 1 else PUSHED), "")
            answer = self.answers.get(f"{key}#{self.diff_reads}", self.answers.get(key, default))
        else:
            answer = self.answers[key]
        if isinstance(answer, Exception):
            raise answer
        return answer

    def methods(self):
        return [argv[5] for argv in self.argvs if argv[3:4] == ["api"]]


def wire(code, uncertain=False):
    return json.dumps({"code": code, "message": "fake", "retryable": False, "uncertain": uncertain})


class NoRealProcesses(unittest.TestCase):
    """Every test runs with process creation, kill and wait patched to fail loudly."""

    def setUp(self):
        for target, name in [(script.subprocess, "Popen"), (script.subprocess, "run"), (script.os, "killpg"),
                             (script.os, "kill"), (script.os, "waitpid"), (script.os, "system")]:
            patcher = mock.patch.object(target, name, side_effect=AssertionError(f"real {name} called"))
            patcher.start()
            self.addCleanup(patcher.stop)

    def run_main(self, args, fake=None, typed=script.CONFIRMATION, env=None):
        fake = fake or Fake()
        out, err = io.StringIO(), io.StringIO()
        with mock.patch.object(sys, "argv", args), mock.patch.dict(script.os.environ, env or {}, clear=True), \
             mock.patch.object(script, "run", fake), \
             mock.patch.object(script.Path, "is_file", return_value=True), \
             mock.patch.object(script.Path, "is_dir", return_value=True), \
             mock.patch("builtins.input", return_value=typed,
                        side_effect=typed if isinstance(typed, BaseException) else None) as asked, \
             contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            try:
                script.main()
                code = 0
            except SystemExit as exit:
                code = exit.code
        return code, out.getvalue(), err.getvalue(), fake, asked


class InterlockTests(NoRealProcesses):
    def test_default_dry_run_starts_nothing_even_in_test_mode(self):
        code, out, _, fake, _ = self.run_main(ARGS, env={"MINICODE_TEST": "1"})
        self.assertEqual(code, 0)
        plan = json.loads(out)
        self.assertTrue(plan["dryRun"])
        self.assertEqual(plan["namespace"], "dev")
        self.assertEqual(fake.argvs, [])

    def test_execute_without_nonempty_approval_is_refused_before_any_process(self):
        for args in (ARGS + ["--execute"], ARGS + ["--execute", "--approval-reference", "  "]):
            with self.subTest(args=args[-1]):
                code, _, _, fake, _ = self.run_main(args)
                self.assertEqual(code, 2)
                self.assertEqual(fake.argvs, [])

    def test_execute_in_test_mode_is_refused_even_with_approval(self):
        for value in ("1", "0", ""):
            with self.subTest(value=value):
                code, _, _, fake, _ = self.run_main(EXECUTE, env={"MINICODE_TEST": value})
                self.assertEqual(code, 2)
                self.assertEqual(fake.argvs, [])

    def test_relative_host_or_cwd_is_refused(self):
        for flag in ("--host", "--cwd"):
            with self.subTest(flag=flag):
                args = list(EXECUTE)
                args[args.index(flag) + 1] = "relative/path"
                code, _, _, fake, _ = self.run_main(args)
                self.assertEqual(code, 2)
                self.assertEqual(fake.argvs, [])

    def test_any_destination_beyond_the_approved_url_is_refused_before_any_git_method(self):
        cases = {
            "second fetch URL": {"remote get-url --all -- origin": (0, f"{URL}\ngit@example.invalid:other.git\n", "")},
            "second push URL": {"remote get-url --push --all -- origin": (0, f"{URL}\ngit@example.invalid:other.git\n", "")},
            "different push URL": {"remote get-url --push --all -- origin": (0, "git@example.invalid:other.git\n", "")},
            "two remotes": {"remote": (0, "origin\nbackup\n", "")},
            "mirror": {"config --bool --get remote.origin.mirror": (0, "true\n", "")},
        }
        for name, answers in cases.items():
            with self.subTest(name):
                code, _, err, fake, asked = self.run_main(EXECUTE, Fake(**answers))
                self.assertEqual(code, script.NO_EFFECT, err)
                self.assertEqual(fake.methods(), [])
                asked.assert_not_called()

    def test_a_clone_not_ready_to_publish_is_refused_before_confirmation(self):
        cases = {
            "already pushed (a rerun)": PUSHED,
            "dirty": {**CLEAN, "total": 1},
            "other branch": {**CLEAN, "branch": "main"},
            "nothing ahead": {**CLEAN, "aheadOfDefault": 0},
            "other base": {**CLEAN, "defaultBranch": "develop"},
        }
        for name, state in cases.items():
            with self.subTest(name):
                fake = Fake(**{"git.diffIndex": (0, json.dumps(state), "")})
                code, _, _, fake, asked = self.run_main(EXECUTE, fake)
                self.assertEqual(code, script.NO_EFFECT)
                self.assertEqual(fake.methods(), ["git.diffIndex"])
                asked.assert_not_called()

    def test_anything_but_the_typed_confirmation_submits_nothing(self):
        for typed in ("", "yes", script.CONFIRMATION.lower(), EOFError()):
            with self.subTest(typed=typed):
                code, _, _, fake, asked = self.run_main(EXECUTE, typed=typed)
                self.assertEqual(code, script.NO_EFFECT)
                asked.assert_called_once()
                self.assertEqual(fake.methods(), ["git.diffIndex"])

    def test_a_timed_out_push_is_unknown_and_never_retried(self):
        fake = Fake(**{"git.push": script.TimedOut(["host"], "partial out", "partial err")})
        code, _, err, fake, _ = self.run_main(EXECUTE, fake)
        self.assertEqual(code, script.EFFECT_UNPROVEN)
        self.assertEqual(fake.methods(), ["git.diffIndex", "git.push"])
        self.assertIn("outcome is unknown", err)
        self.assertIn("partial out", err)
        self.assertIn("Don't rerun", err)

    def test_a_server_error_after_push_is_not_reported_as_definitive(self):
        for method, uncertain in (("git.push", False), ("git.push", True), ("git.prCreate", False)):
            with self.subTest(method=method, uncertain=uncertain):
                fake = Fake(**{method: (1, "", wire("internal", uncertain) + "\n")})
                code, _, err, fake, _ = self.run_main(EXECUTE, fake)
                self.assertEqual(code, script.EFFECT_UNPROVEN)
                self.assertIn("doesn't prove", err)
                self.assertIn(f"uncertain={uncertain}", err)
                self.assertEqual("marked this error uncertain" in err, uncertain)
                self.assertEqual(fake.methods().count(method), 1)

    def test_a_pre_effect_timeout_submits_nothing(self):
        fake = Fake(**{"git.diffIndex": script.TimedOut(["host"], "", "")})
        code, _, err, fake, asked = self.run_main(EXECUTE, fake)
        self.assertEqual(code, script.NO_EFFECT)
        self.assertIn("no effect was submitted", err)
        asked.assert_not_called()

    def test_a_command_that_cannot_start_keeps_the_submitted_state(self):
        cases = {
            "status, before any effect": ({"status": OSError(2, "No such file")}, script.NO_EFFECT, []),
            "readback after push": ({"git.diffIndex#2": OSError(8, "Exec format error")}, script.EFFECT_UNPROVEN,
                                    ["git.diffIndex", "git.push", "git.diffIndex"]),
        }
        for name, (answers, expected, methods) in cases.items():
            with self.subTest(name):
                code, _, err, fake, _ = self.run_main(EXECUTE, Fake(**answers))
                self.assertEqual(code, expected, err)
                self.assertIn("could not start", err)
                self.assertNotIn("Traceback", err)
                self.assertEqual(fake.methods(), methods)

    def test_success_pushes_opens_and_reads_back_in_order(self):
        code, out, err, fake, asked = self.run_main(EXECUTE)
        self.assertEqual(code, 0, err)
        self.assertIn("H-GIT-REAL: PASS", out)
        self.assertIn(f"pull request: {PR_URL}", out)
        asked.assert_called_once()
        self.assertEqual(fake.methods(), ["git.diffIndex", "git.push", "git.diffIndex", "git.prCreate", "git.prStatus"])
        for argv in fake.argvs:
            if argv[0] == HOST:
                self.assertEqual(argv[1:3], ["--namespace", "dev"])
        created = next(argv for argv in fake.argvs if argv[5:6] == ["git.prCreate"])
        self.assertEqual(json.loads(created[6]), {"cwd": CWD, "title": script.TITLE, "body": script.BODY,
                                                  "base": "main", "head": "h-git-real/scratch"})
        self.assertNotIn("fake-test-approval", " ".join(" ".join(argv) for argv in fake.argvs))

    def test_a_readback_that_misses_the_new_pull_request_fails_unproven(self):
        code, _, _, _, _ = self.run_main(EXECUTE, Fake(**{"git.prStatus": (0, "{}", "")}))
        self.assertEqual(code, script.EFFECT_UNPROVEN)


class BoundedRunTests(NoRealProcesses):
    """`run` against a mocked Popen object: what it asks of the OS, not a live process tree."""

    def process(self, *communicates):
        process = mock.Mock(pid=4242, returncode=0)
        process.communicate.side_effect = list(communicates)
        return process

    def test_a_normal_exit_returns_its_output_and_kills_nothing(self):
        process = self.process((b"out", b"err"))
        with mock.patch.object(script.subprocess, "Popen", return_value=process) as popen:
            self.assertEqual(script.run(["/x"]), (0, "out", "err"))
        self.assertTrue(popen.call_args.kwargs["start_new_session"])
        process.communicate.assert_called_once_with(timeout=script.STEP_DEADLINE_SECONDS)

    def test_past_the_deadline_only_its_own_group_is_killed_and_partial_output_kept(self):
        expired = script.subprocess.TimeoutExpired(["/x"], 600, output=b"early", stderr=b"")
        process = self.process(expired, (b"early and late", b"tail"))
        with mock.patch.object(script.subprocess, "Popen", return_value=process), \
             mock.patch.object(script.os, "killpg", side_effect=None) as killpg, \
             self.assertRaises(script.TimedOut) as timed_out:
            script.run(["/x"])
        killpg.assert_called_once_with(4242, signal.SIGKILL)
        self.assertEqual(process.communicate.call_args.kwargs, {"timeout": script.REAP_SECONDS})
        self.assertEqual((timed_out.exception.stdout, timed_out.exception.stderr), ("early and late", "tail"))
        self.assertEqual(timed_out.exception.cleanup, "")
        process.wait.assert_not_called()

    def held_past_the_kill(self, wait):
        first = script.subprocess.TimeoutExpired(["/x"], 600, output=b"early", stderr=None)
        held = script.subprocess.TimeoutExpired(["/x"], 5, output=None, stderr=None)
        process = self.process(first, held)
        process.wait.side_effect = wait
        with mock.patch.object(script.subprocess, "Popen", return_value=process), \
             mock.patch.object(script.os, "killpg", side_effect=None) as killpg, \
             self.assertRaises(script.TimedOut) as timed_out:
            script.run(["/x"])
        killpg.assert_called_once_with(4242, signal.SIGKILL)
        process.wait.assert_called_once_with(timeout=script.REAP_SECONDS)
        process.stdout.close.assert_called_once()
        self.assertEqual(timed_out.exception.stdout, "early")
        return timed_out.exception

    def test_pipes_held_past_the_kill_still_reap_the_leader_and_say_so(self):
        timed_out = self.held_past_the_kill(wait=None)
        self.assertIn("may still hold its output pipes", timed_out.cleanup)

    def test_a_leader_not_reaped_in_time_is_reported_not_waited_on(self):
        timed_out = self.held_past_the_kill(wait=script.subprocess.TimeoutExpired(["/x"], 5))
        self.assertIn("not reaped within 5 s", timed_out.cleanup)
        self.assertIn("Cleanup incomplete", timed_out.details())
        self.assertIn("early", timed_out.details())


if __name__ == "__main__":
    unittest.main()
