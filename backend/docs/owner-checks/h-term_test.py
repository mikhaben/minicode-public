"""Fake-safe checks of the H-TERM script's interlocks and its typed input; no real API calls."""

import base64
import contextlib
import importlib.util
import io
import json
from pathlib import Path
import sys
import unittest
from unittest import mock

sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("h_term", Path(__file__).with_name("h-term.py"))
script = importlib.util.module_from_spec(spec)
spec.loader.exec_module(script)


def lines(*items):
    return io.StringIO("".join(json.dumps(item) + "\n" for item in items))


def output(offset, text):
    return {"offset": offset, "bytes": base64.b64encode(text).decode()}


class OwnerTermScriptTests(unittest.TestCase):
    ARGS = ["h-term.py", "--host", "/not/a/real/host", "--cwd", "/not/a/real/scratch"]

    def run_main(self, args, env):
        printed = io.StringIO()
        with mock.patch.object(sys, "argv", args), mock.patch.dict(script.os.environ, env, clear=True), \
             mock.patch.object(script.subprocess, "run", side_effect=AssertionError("must not execute a process")), \
             mock.patch.object(script.subprocess, "Popen", side_effect=AssertionError("must not start a subscription")), \
             contextlib.redirect_stdout(printed), contextlib.redirect_stderr(io.StringIO()):
            script.main()
        return printed.getvalue()

    def test_default_dry_run_never_calls_the_binary(self):
        plan = json.loads(self.run_main(self.ARGS, {"MINICODE_TEST": "1"}))
        self.assertTrue(plan["dryRun"])
        self.assertEqual(plan["namespace"], "dev")
        self.assertEqual([step.get("inputStdin") for step in plan["plan"] if "inputStdin" in step],
                         [script.PATH_COMMAND])

    def test_execute_without_recorded_approval_is_refused_before_any_call(self):
        with self.assertRaises(SystemExit) as refused:
            self.run_main(self.ARGS + ["--execute"], {})
        self.assertEqual(refused.exception.code, 2)

    def test_execute_in_automated_test_mode_is_refused_even_with_approval_argument(self):
        with self.assertRaises(SystemExit) as refused:
            self.run_main(self.ARGS + ["--execute", "--approval-reference", "fake-test-approval"],
                          {"MINICODE_TEST": "1"})
        self.assertEqual(refused.exception.code, 2)

    def test_path_is_typed_raw_through_input_stdin_and_read_from_the_output(self):
        stdout = lines(
            {"t": "snap", "data": {"end": 7, "replayBytes": 0}, "cursor": "boot.7"},
            output(7, b"printf 'H_TERM_PATH=%s\\n' \"$PATH\"\r\n\x1b[?2004l"),
            output(46, b"H_TERM_PATH=/usr/bin:/bin\r\n"),
        )
        stdin = io.StringIO()
        stdin.close = mock.Mock()
        process = mock.Mock(stdout=stdout, stdin=stdin)
        with mock.patch.object(script.subprocess, "Popen", return_value=process) as popen, \
             mock.patch.object(script.threading, "Timer"):
            path = script.login_path("/not/a/real/host", "terminal", "boot.7")
        self.assertEqual(path, "/usr/bin:/bin")
        argv = popen.call_args.args[0]
        self.assertEqual(argv[-3:], ["--cursor", "boot.7", "--input-stdin"])
        self.assertEqual(stdin.getvalue(), script.PATH_COMMAND)
        stdin.close.assert_called_once()
        process.terminate.assert_called_once()
        process.wait.assert_called_once()


if __name__ == "__main__":
    unittest.main()
