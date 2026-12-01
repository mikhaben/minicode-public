#!/usr/bin/env python3
"""H-TERM: print an API plan by default; execute only with recorded owner approval."""

import argparse
import base64
import json
import os
from pathlib import Path
import subprocess
import threading

# Owner-check policy, as H-DEV-REAL and H-HARNESSES: bounded well above a login shell's start.
STEP_DEADLINE_SECONDS = 600
# Owner-check cleanup policy, as H-HARNESSES: reap a subscription gracefully for 5 seconds,
# then kill and reap it.
SUBSCRIPTION_REAP_SECONDS = 5
# Typed into the shell; the echo of the typed line has `%s` where the printed line has the PATH.
PATH_MARKER = "H_TERM_PATH="
PATH_COMMAND = f"printf '{PATH_MARKER}%s\\n' \"$PATH\"\n"


def api(host, *args):
    return [host, "--namespace", "dev", "api", *args]


def call(host, method, params):
    result = subprocess.run(
        api(host, "call", method, json.dumps(params)),
        check=True, capture_output=True, text=True,
        timeout=STEP_DEADLINE_SECONDS,
    )
    return json.loads(result.stdout)


class Subscription:
    """One `api sub terminal` process; a client that connects, reads, then disconnects."""

    def __init__(self, host, terminal, cursor=None, typed=None):
        args = ["sub", "terminal", json.dumps({"terminalId": terminal})]
        if cursor:
            args += ["--cursor", cursor]
        if typed is not None:
            args.append("--input-stdin")
        self.process = subprocess.Popen(
            api(host, *args), stdout=subprocess.PIPE, text=True,
            stdin=subprocess.PIPE if typed is not None else None,
        )
        if typed is not None:
            # Raw bytes, sent once; closing stdin ends only the input.
            self.process.stdin.write(typed)
            self.process.stdin.close()
        self.timer = threading.Timer(STEP_DEADLINE_SECONDS, self.process.terminate)
        self.timer.daemon = True
        self.timer.start()

    def line(self):
        line = self.process.stdout.readline()
        if not line:
            raise RuntimeError(f"the subscription ended or exceeded {STEP_DEADLINE_SECONDS}s")
        return json.loads(line)

    def close(self):
        self.timer.cancel()
        self.process.terminate()
        try:
            self.process.wait(timeout=SUBSCRIPTION_REAP_SECONDS)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()
        self.process.stdout.close()


def attach(host, terminal):
    """A fresh attach: the snapshot, its replay to `replayBytes`, then, when the shell printed
    nothing yet, live output until some arrives. Returns the replayed and live text and the
    cursor after the last byte read."""
    sub = Subscription(host, terminal)
    try:
        snap = sub.line()
        if snap.get("t") != "snap":
            raise RuntimeError(f"expected the snapshot, got {snap}")
        boot = snap["cursor"].rsplit(".", 1)[0]
        replayed = b""
        while len(replayed) < snap["data"]["replayBytes"]:
            item = sub.line()
            if not item.get("replay"):
                raise RuntimeError(f"live output before the replay's end: {item}")
            replayed += base64.b64decode(item["bytes"])
        end = snap["data"]["end"]
        live = b""
        while not live and not replayed:
            item = sub.line()
            if "offset" not in item:
                continue
            if item["offset"] != end + len(live):
                raise RuntimeError(f"live output at {item['offset']}, expected {end + len(live)}")
            live += base64.b64decode(item["bytes"])
        return replayed, live, f"{boot}.{end + len(live)}"
    finally:
        sub.close()


def login_path(host, terminal, cursor):
    """Types PATH_COMMAND from `cursor` on and returns the PATH the login shell prints."""
    sub = Subscription(host, terminal, cursor, typed=PATH_COMMAND)
    try:
        snap = sub.line()
        if snap.get("t") != "snap":
            raise RuntimeError(f"expected the snapshot, got {snap}")
        printed = b""
        while True:
            item = sub.line()
            if "offset" in item:
                printed += base64.b64decode(item["bytes"])
            for line in printed.decode("utf-8", "replace").replace("\r", "\n").split("\n")[:-1]:
                # A shell may put control sequences ahead of the output on its line.
                at = line.find(PATH_MARKER + "/")
                if at >= 0:
                    return line[at + len(PATH_MARKER):]
    finally:
        sub.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host", required=True, help="absolute path to built minicode-host")
    parser.add_argument("--cwd", required=True, help="absolute path to an owner-created scratch folder")
    parser.add_argument("--execute", action="store_true", help="real calls: requires current recorded owner approval")
    parser.add_argument("--approval-reference", help="owner's recorded approval covering this run")
    args = parser.parse_args()
    plan = [
        {"method": "terminals.create", "params": {"cwd": args.cwd, "cols": 80, "rows": 24}},
        {"topic": "terminal", "until": "the login shell's first output (its prompt) after the replay"},
        {"method": "terminals.status"},
        {"method": "terminals.resize", "params": {"cols": 100, "rows": 30}},
        {"topic": "terminal", "cursor": "<bootId>.<offset after the prompt>", "until": "snapshot with no replay"},
        {"topic": "terminal", "cursor": "<bootId>.<offset after the prompt>", "inputStdin": PATH_COMMAND,
         "until": f"a line {PATH_MARKER}/…: the login shell's PATH"},
        {"method": "terminals.kill"},
        {"topic": "terminal", "until": "the exit event"},
    ]
    if not args.execute:
        print(json.dumps({"dryRun": True, "namespace": "dev", "host": args.host, "plan": plan}, indent=2))
        return
    if not args.approval_reference or os.environ.get("MINICODE_TEST") == "1":
        parser.error("execution requires recorded owner approval and is forbidden in automated test mode")
    if not Path(args.host).is_absolute() or not Path(args.host).is_file():
        parser.error("--host must name an existing absolute binary path")
    if not Path(args.cwd).is_absolute() or not Path(args.cwd).is_dir():
        parser.error("--cwd must name an existing absolute scratch folder")
    print(f"Owner approval: {args.approval_reference}")
    terminal = call(args.host, "terminals.create", {"cwd": args.cwd, "cols": 80, "rows": 24})["terminalId"]
    killed = False
    try:
        replayed, live, cursor = attach(args.host, terminal)
        print(f"prompt: {(replayed + live)!r}")
        status = call(args.host, "terminals.status", {"terminalId": terminal})
        if not status["running"]:
            raise RuntimeError(f"the shell isn't running after its prompt: {status}")
        resized = call(args.host, "terminals.resize", {"terminalId": terminal, "cols": 100, "rows": 30})
        if (resized["cols"], resized["rows"]) != (100, 30):
            raise RuntimeError(f"resize not applied: {resized}")
        resumed = Subscription(args.host, terminal, cursor)
        try:
            snap = resumed.line()
            expected = int(cursor.rsplit(".", 1)[1])
            if snap.get("t") != "snap" or snap["data"]["replayBytes"] != 0 or snap["data"]["end"] != expected:
                raise RuntimeError(f"the reconnect didn't resume at {cursor}: {snap}")
        finally:
            resumed.close()
        print(f"resumed at {cursor}")
        print(f"PATH: {login_path(args.host, terminal, cursor)}")
        # Watching before the kill: the killed terminal leaves the list once its shell exits.
        watch = Subscription(args.host, terminal, cursor)
        try:
            watch.line()
            call(args.host, "terminals.kill", {"terminalId": terminal})
            killed = True
            while True:
                item = watch.line()
                if item.get("t") == "evt" and "exit" in item["data"]:
                    print(f"exit: {item['data']['exit']}")
                    break
        finally:
            watch.close()
    finally:
        if not killed:
            call(args.host, "terminals.kill", {"terminalId": terminal})
    print("H-TERM: PASS")


if __name__ == "__main__":
    main()
