"""Fake-safe checks of the owner script's dry-run and execution interlocks; no real API calls."""

import contextlib
import importlib.util
import io
import json
from pathlib import Path
import sys
import unittest
from unittest import mock

sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("h_harnesses", Path(__file__).with_name("h-harnesses.py"))
script = importlib.util.module_from_spec(spec)
spec.loader.exec_module(script)


class OwnerHarnessScriptTests(unittest.TestCase):
    def args(self):
        return ["h-harnesses.py", "--host", "/not/a/real/host", "--cwd", "/not/a/real/project",
                *[arg for harness in script.HARNESSES
                  for arg in ("--model", f"{harness}={harness}:fixture-model")]]

    def run_main(self, args, env):
        output = io.StringIO()
        with mock.patch.object(sys, "argv", args), mock.patch.dict(script.os.environ, env, clear=True), \
             mock.patch.object(script.subprocess, "run", side_effect=AssertionError("must not execute a process")), \
             mock.patch.object(script.subprocess, "Popen", side_effect=AssertionError("must not start a subscription")), \
             contextlib.redirect_stdout(output), contextlib.redirect_stderr(io.StringIO()):
            script.main()
        return output.getvalue()

    def test_default_dry_run_never_calls_binary_or_subscription(self):
        plan = json.loads(self.run_main(self.args(), {"MINICODE_TEST": "1"}))
        self.assertTrue(plan["dryRun"])
        self.assertEqual(plan["namespace"], "dev")
        self.assertEqual([item["params"]["harness"] for item in plan["plan"]
                          if item.get("method") == "sessions.create"], list(script.HARNESSES))
        for item in plan["plan"]:
            if item.get("method") == "sessions.create":
                params = item["params"]
                self.assertNotIn("title", params)
                self.assertEqual(params["presentation"]["title"], f"H-HARNESSES {params['harness']}")
        self.assertEqual(sum(item.get("method") == "sessions.send" for item in plan["plan"]), 4)
        self.assertEqual(sum(item.get("topic") == "session" for item in plan["plan"]), 4)

    def test_missing_fixed_title_refuses_send_on_fake_snapshot(self):
        snapshot = {"data": {"kind": "snapshot", "value": {"session": {"title": "Claude"}}}}
        sub = mock.Mock(stdout=io.StringIO(json.dumps(snapshot) + "\n"))
        with mock.patch.object(script.subprocess, "Popen", return_value=sub), \
             mock.patch.object(script.subprocess, "run", side_effect=AssertionError("must not send")) as call, \
             mock.patch.object(script.threading, "Timer"):
            with self.assertRaisesRegex(RuntimeError, "did not install the fixed title"):
                script.turn("/not/a/real/host", "project", "session", "claude")
        call.assert_not_called()
        sub.terminate.assert_called_once()
        sub.wait.assert_called_once()

    def test_apply_follows_real_session_updates(self):
        # Codex E2E: the first snapshot of an empty session has no `blocks`, and a delta that
        # keeps the block order carries no `blockIds`.
        value = script.apply(None, {"kind": "snapshot", "value": {"session": {"title": "t"}}})
        user = {"id": "u1", "role": "user", "text": "reply ok"}
        value = script.apply(value, {"kind": "delta", "base": 1, "blockIds": ["u1"], "blocks": [user],
                                     "value": {"session": {"title": "t"}}})
        reply = {"id": "a1", "role": "assistant", "text": "o"}
        value = script.apply(value, {"kind": "delta", "base": 2, "blockIds": ["u1", "a1"], "blocks": [reply],
                                     "value": {"session": {"title": "t"}}})
        value = script.apply(value, {"kind": "delta", "base": 3, "blocks": [dict(reply, text="ok")],
                                     "value": {"session": {"title": "t"}}})
        value = script.apply(value, {"kind": "delta", "base": 4, "value": {"session": {"title": "t"}}})
        self.assertEqual([block["text"] for block in value["session"]["blocks"]], ["reply ok", "ok"])

    def test_execute_without_recorded_approval_is_refused_before_any_call(self):
        with self.assertRaises(SystemExit) as refused:
            self.run_main(self.args() + ["--execute"], {})
        self.assertEqual(refused.exception.code, 2)

    def test_execute_in_automated_test_mode_is_refused_even_with_approval_argument(self):
        with self.assertRaises(SystemExit) as refused:
            self.run_main(self.args() + ["--execute", "--approval-reference", "fake-test-approval"], {"MINICODE_TEST": "1"})
        self.assertEqual(refused.exception.code, 2)


if __name__ == "__main__":
    unittest.main()
