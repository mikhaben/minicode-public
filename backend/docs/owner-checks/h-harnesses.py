#!/usr/bin/env python3
"""H-HARNESSES: print an API plan by default; execute only with recorded owner approval."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import threading

HARNESSES = ("claude", "codex", "opencode", "pi")
# Owner-check policy, as H-DEV-REAL: bounded well above one text-only turn.
TURN_DEADLINE_SECONDS = 600
# Owner-check cleanup policy: reap a subscription gracefully for 5 seconds, then kill/reap it.
SUBSCRIPTION_REAP_SECONDS = 5
PROMPT = "Reply with exactly H_HARNESSES_PONG. Do not use tools."


def api(host, *args):
    return [host, "--namespace", "dev", "api", *args]


def call(host, method, params):
    result = subprocess.run(
        api(host, "call", method, json.dumps(params)),
        check=True, capture_output=True, text=True,
        timeout=TURN_DEADLINE_SECONDS,
    )
    return json.loads(result.stdout)


def apply(value, sync):
    if sync["kind"] == "snapshot":
        return sync["value"]
    if sync["kind"] == "unchanged":
        return value
    if sync["kind"] != "delta" or value is None:
        raise RuntimeError(f"unsupported session update: {sync['kind']}")
    # An empty session's snapshot has no `blocks`, and a delta names the block order only when
    # it changed (`SessionSync::Delta.block_ids`).
    previous = value["session"].get("blocks", [])
    order = sync.get("blockIds")
    if order is None:
        order = [block["id"] for block in previous]
    blocks = {block["id"]: block for block in previous}
    blocks.update({block["id"]: block for block in sync.get("blocks", [])})
    value = sync["value"]
    value["session"]["blocks"] = [blocks[key] for key in order]
    return value


def latest_turn(host, project, session):
    # latestTurn belongs to the list summary, not the session transcript subscription.
    sub = subprocess.Popen(
        api(host, "sub", "sessions.list", json.dumps({"projectId": project})),
        stdout=subprocess.PIPE, text=True,
    )
    timer = threading.Timer(TURN_DEADLINE_SECONDS, sub.terminate)
    timer.daemon = True
    timer.start()
    try:
        line = sub.stdout.readline()
        if not line:
            raise RuntimeError("session-list subscription ended before its snapshot")
        rows = json.loads(line)["data"]
        return next(row["latestTurn"] for row in rows if row["id"] == session)
    finally:
        timer.cancel()
        sub.terminate()
        try:
            sub.wait(timeout=SUBSCRIPTION_REAP_SECONDS)
        except subprocess.TimeoutExpired:
            sub.kill()
            sub.wait()
        sub.stdout.close()


def turn(host, project, session, harness):
    sub = subprocess.Popen(
        api(host, "sub", "session", json.dumps({"sessionId": session})),
        stdout=subprocess.PIPE, text=True,
    )
    timer = threading.Timer(TURN_DEADLINE_SECONDS, sub.terminate)
    timer.daemon = True
    timer.start()
    value = None
    sent = False
    streamed = False
    try:
        for line in sub.stdout:
            value = apply(value, json.loads(line)["data"])
            if not sent:
                if value["session"]["title"] != f"H-HARNESSES {harness}":
                    raise RuntimeError("creation did not install the fixed title; refusing a title CLI run")
                # Positive subscription snapshot before sending; no timestamp or sleep race.
                call(host, "sessions.send", {"sessionId": session, "text": PROMPT})
                sent = True
            blocks = value["session"]["blocks"]
            streamed = streamed or any(
                block["role"] == "assistant" and block.get("streaming")
                for block in blocks
            )
            if value["status"] != "idle" or not value.get("runId"):
                continue
            latest = latest_turn(host, project, session)
            errors = [block.get("text", "") for block in blocks
                      if block["role"] == "system" and block.get("notice") == "error"]
            answer = "".join(block.get("text", "") for block in blocks
                             if block["role"] == "assistant")
            if latest["state"] != "settled" or errors or "H_HARNESSES_PONG" not in answer:
                raise RuntimeError(f"{harness}: failed turn: {latest}, errors={errors}, answer={answer!r}")
            print(f"{harness}: PASS; streamed intermediate save={streamed}; answer={answer!r}")
            return
        raise RuntimeError(f"{harness}: subscription ended or exceeded {TURN_DEADLINE_SECONDS}s without settlement")
    finally:
        timer.cancel()
        sub.terminate()
        try:
            sub.wait(timeout=SUBSCRIPTION_REAP_SECONDS)
        except subprocess.TimeoutExpired:
            sub.kill()
            sub.wait()
        sub.stdout.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host", required=True, help="absolute path to built minicode-host")
    parser.add_argument("--cwd", required=True, help="absolute path to owner-created scratch project")
    parser.add_argument("--harness", action="append", choices=HARNESSES)
    parser.add_argument("--model", action="append", required=True, help="HARNESS=installed model id, including its harness prefix")
    parser.add_argument("--execute", action="store_true", help="real calls: requires current recorded owner approval")
    parser.add_argument("--approval-reference", help="owner's recorded approval covering this run and its accounts/resources")
    args = parser.parse_args()
    models = {}
    for entry in args.model:
        harness, separator, model = entry.partition("=")
        if not separator or harness not in HARNESSES or not model.startswith(f"{harness}:") or harness in models:
            parser.error(f"invalid or duplicate --model {entry!r}")
        models[harness] = model
    harnesses = args.harness or list(HARNESSES)
    if set(harnesses) - models.keys():
        parser.error("give an explicit --model for every selected harness")
    plan = [{"method": "projects.open", "params": {"cwd": args.cwd}}]
    for harness in harnesses:
        plan.extend([
            {"method": "sessions.create", "params": {"projectId": "<project>", "harness": harness,
                "model": models[harness], "runtimeMode": "supervised", "presentation": {"title": f"H-HARNESSES {harness}"}}},
            {"topic": "session", "params": {"sessionId": "<session>"}, "until": "status=idle; verify latestTurn.state=settled in sessions.list snapshot"},
            {"method": "sessions.send", "params": {"sessionId": "<session>", "text": PROMPT}},
        ])
    if not args.execute:
        print(json.dumps({"dryRun": True, "namespace": "dev", "host": args.host, "plan": plan}, indent=2))
        return
    if not args.approval_reference or os.environ.get("MINICODE_TEST") == "1":
        parser.error("execution requires recorded owner approval and is forbidden in automated test mode")
    if not Path(args.host).is_absolute() or not Path(args.host).is_file():
        parser.error("--host must name an existing absolute binary path")
    if not Path(args.cwd).is_absolute() or not Path(args.cwd).is_dir():
        parser.error("--cwd must name an existing absolute scratch project")
    print(f"Owner approval: {args.approval_reference}")
    project = call(args.host, "projects.open", {"cwd": args.cwd})["id"]
    for harness in harnesses:
        session = call(args.host, "sessions.create", {"projectId": project, "harness": harness,
            "model": models[harness], "runtimeMode": "supervised", "presentation": {"title": f"H-HARNESSES {harness}"}})["sessionId"]
        turn(args.host, project, session, harness)
    print("H-HARNESSES: PASS")


if __name__ == "__main__":
    main()
