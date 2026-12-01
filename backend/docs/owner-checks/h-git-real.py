#!/usr/bin/env python3
"""H-GIT-REAL: print an API plan by default; execute only with recorded owner approval."""

import argparse
import json
import os
from pathlib import Path
import signal
import subprocess
import sys

# Owner-check policy, as H-DEV-REAL, H-HARNESSES and H-TERM: each external process is bounded
# well above one push or one `gh pr create`.
STEP_DEADLINE_SECONDS = 600
# Owner-check cleanup policy, as H-HARNESSES and H-TERM: after the kill, read what is left of the
# output for 5 seconds; a descendant that left the process group may hold the pipes open.
REAP_SECONDS = 5
# Local, read-only Git on the scratch clone, as the owner's shell sees it. The daemon runs the Git
# its own environment finds.
GIT = "/usr/bin/git"
CONFIRMATION = "PUSH-AND-OPEN-PR"
TITLE = "H-GIT-REAL scratch check"
BODY = "Disposable pull request opened by Minicode's H-GIT-REAL owner check. Safe to close without merging."
# Exit codes: 1 nothing was submitted to the daemon as an effect; 3 git.push was submitted, so the
# remote may have changed and the owner inspects it by hand.
NO_EFFECT = 1
EFFECT_UNPROVEN = 3


class TimedOut(Exception):
    """`cleanup`: empty when the group was killed and its leader reaped, else what is left."""

    def __init__(self, argv, stdout, stderr, cleanup=""):
        super().__init__(f"{argv[0]} passed the {STEP_DEADLINE_SECONDS} s ceiling")
        self.stdout, self.stderr, self.cleanup = stdout, stderr, cleanup

    def details(self):
        cleanup = f" Cleanup incomplete: {self.cleanup}." if self.cleanup else ""
        return f"{cleanup} Output so far: {self.stdout}{self.stderr}"


class Failed(Exception):
    """The run stops. `submitted`: git.push was already sent to the daemon."""

    def __init__(self, message, submitted):
        super().__init__(message)
        self.submitted = submitted


def run(argv):
    """The one place a process starts. It leads a new process group; past the deadline that group
    alone is killed, its leader reaped and the partial output kept. Returns (exit code, stdout,
    stderr) as text; raises TimedOut with the output read before and during the kill, and OSError
    when the process can't start."""
    process = subprocess.Popen(
        argv, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        start_new_session=True,
    )
    try:
        out, err = process.communicate(timeout=STEP_DEADLINE_SECONDS)
    except subprocess.TimeoutExpired as expired:
        out, err = expired.stdout or b"", expired.stderr or b""
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        cleanup = ""
        try:
            # Retrying communicate loses no output read so far, and reaps the leader.
            out, err = process.communicate(timeout=REAP_SECONDS)
        except subprocess.TimeoutExpired as held:
            out, err = held.stdout or out, held.stderr or err
            process.stdout.close()
            process.stderr.close()
            try:
                process.wait(timeout=REAP_SECONDS)
                cleanup = f"a process outside group {process.pid} may still hold its output pipes"
            except subprocess.TimeoutExpired:
                cleanup = f"pid {process.pid} was killed but not reaped within {REAP_SECONDS} s"
        raise TimedOut(argv, text(out), text(err), cleanup) from None
    return process.returncode, text(out), text(err)


def text(data):
    return data.decode("utf-8", "replace") if isinstance(data, bytes) else data


def wire_error(stderr):
    """The server's WireError, which `api call` prints as one JSON line on stderr; None for a
    disconnect or any other failure line."""
    try:
        error = json.loads(stderr.strip().splitlines()[-1])
    except (ValueError, IndexError):
        return None
    return error if isinstance(error, dict) and "code" in error else None


def describe(label, code, err, submitted):
    error = wire_error(err)
    if error is not None:
        detail = (f"code={error.get('code')} reason={error.get('reason')} uncertain={error.get('uncertain')} "
                  f"retryable={error.get('retryable')}: {error.get('message')}")
    else:
        detail = err.strip() or "no output"
    message = f"{label} exited {code}: {detail}"
    if submitted:
        message += (". An error answer after git.push was submitted doesn't prove the remote and the pull "
                    "request list are unchanged")
        if error is not None and error.get("uncertain"):
            message += "; the daemon marked this error uncertain"
    return message


def local_git(cwd, *args, allow=(0,)):
    """Read-only Git on the scratch clone; its stdout lines."""
    try:
        code, out, err = run([GIT, "-C", cwd, *args])
    except TimedOut as expired:
        raise Failed(f"git {args[0]} passed the {STEP_DEADLINE_SECONDS} s ceiling; its process group was "
                     f"killed; nothing was submitted.{expired.details()}", submitted=False) from None
    except OSError as error:
        raise Failed(f"git {args[0]} could not start ({error}); nothing was submitted", submitted=False) from None
    if code not in allow:
        raise Failed(f"git {' '.join(args)} exited {code}: {err.strip()}", submitted=False)
    return out.splitlines() if code == 0 else []


def daemon(host, label, args, submitted):
    """One `minicode-host --namespace dev …` command; its one JSON line. `submitted`: git.push was
    sent before or by this command. Killing the CLI doesn't cancel work the daemon admitted, so a
    timeout then leaves the outcome unknown; nothing is retried."""
    try:
        code, out, err = run([host, "--namespace", "dev", *args])
    except TimedOut as expired:
        message = (f"{label} passed the {STEP_DEADLINE_SECONDS} s ceiling and its CLI process group was killed. "
                   "That cancels nothing the daemon already admitted")
        message += ("; the outcome is unknown" if submitted else "; no effect was submitted")
        raise Failed(f"{message}.{expired.details()}", submitted) from None
    except OSError as error:
        message = f"{label} could not start ({error})"
        message += ("; the outcome from git.push on is unproven" if submitted
                    else "; no effect was submitted")
        raise Failed(message, submitted) from None
    if code != 0:
        raise Failed(describe(label, code, err, submitted), submitted)
    try:
        return json.loads(out)
    except ValueError as error:
        raise Failed(f"{label} printed unreadable JSON ({error}): {out.strip()}", submitted) from None


def call(host, method, params, submitted=False):
    return daemon(host, method, ["api", "call", method, json.dumps(params)], submitted)


def plan(args):
    cwd = {"cwd": args.cwd}
    return [
        {"read": "minicode-host --namespace dev status", "expect": "running, namespace dev"},
        {"read": f"{GIT} -C {args.cwd} remote; remote get-url --all; remote get-url --push --all; "
                 "config --bool --get remote.<remote>.mirror",
         "expect": f"one remote whose fetch and push URLs are exactly [{args.remote_url}], not a mirror"},
        {"method": "git.diffIndex", "params": cwd,
         "expect": f"branch {args.branch}, total 0, no upstream, that remote, defaultBranch {args.base}, "
                   "aheadOfDefault >= 1, headPushed false"},
        {"confirm": CONFIRMATION},
        {"method": "git.push", "params": cwd, "effect": f"publishes {args.branch}: git push -u <remote> HEAD"},
        {"method": "git.diffIndex", "params": cwd, "expect": f"upstream <remote>/{args.branch}, ahead 0, headPushed true"},
        {"method": "git.prCreate", "params": {**cwd, "title": TITLE, "body": BODY, "base": args.base, "head": args.branch},
         "effect": "publishes a pull request through gh"},
        {"method": "git.prStatus", "params": cwd, "expect": "the same URL, state open"},
    ]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host", required=True, help="absolute path to built minicode-host")
    parser.add_argument("--cwd", required=True, help="absolute path to the owner's scratch clone")
    parser.add_argument("--remote-url", required=True, help="the one approved remote URL")
    parser.add_argument("--branch", required=True, help="the new scratch branch to publish")
    parser.add_argument("--base", required=True, help="the remote's default branch")
    parser.add_argument("--execute", action="store_true", help="real calls: requires current recorded owner approval")
    parser.add_argument("--approval-reference", default="", help="owner's recorded approval covering this run")
    args = parser.parse_args()
    if not (Path(args.host).is_absolute() and Path(args.cwd).is_absolute()):
        parser.error("--host and --cwd must be absolute paths")
    if args.branch == args.base:
        parser.error("--branch must be a new scratch branch, not the base")
    if not args.execute:
        print(json.dumps({"dryRun": True, "namespace": "dev", "host": args.host, "plan": plan(args)}, indent=2))
        return
    if not args.approval_reference.strip() or "MINICODE_TEST" in os.environ:
        parser.error("execution requires recorded owner approval and is forbidden in automated test mode")
    if not Path(args.host).is_file():
        parser.error("--host must name an existing binary")
    if not Path(args.cwd).is_dir():
        parser.error("--cwd must name an existing scratch clone")
    print(f"Owner approval: {args.approval_reference}")
    try:
        execute(args)
    except Failed as failure:
        print(f"H-GIT-REAL: FAIL, {failure}", file=sys.stderr)
        if failure.submitted:
            print("git.push was submitted: look at the remote's branches and pull requests by hand and record "
                  "what is there. Don't rerun this check; nothing was retried or undone.", file=sys.stderr)
            sys.exit(EFFECT_UNPROVEN)
        sys.exit(NO_EFFECT)


def execute(args):
    host, cwd, branch, base = args.host, args.cwd, args.branch, args.base
    params = {"cwd": cwd}

    # Reads only; nothing is submitted.
    state = daemon(host, "status", ["status"], submitted=False)
    print(f"daemon: {json.dumps(state)}")
    if state.get("running") is not True or state.get("namespace") != "dev":
        raise Failed("the dev daemon is not running", submitted=False)
    remotes = local_git(cwd, "remote")
    if len(remotes) != 1:
        raise Failed(f"{cwd} needs exactly one remote, found {remotes}", submitted=False)
    remote = remotes[0]
    fetch_urls = local_git(cwd, "remote", "get-url", "--all", "--", remote)
    push_urls = local_git(cwd, "remote", "get-url", "--push", "--all", "--", remote)
    if fetch_urls != [args.remote_url] or push_urls != [args.remote_url]:
        raise Failed(f"remote {remote} fetches from {fetch_urls} and pushes to {push_urls}; "
                     f"only [{args.remote_url!r}] is approved", submitted=False)
    if local_git(cwd, "config", "--bool", "--get", f"remote.{remote}.mirror", allow=(0, 1)) == ["true"]:
        raise Failed(f"remote {remote} is a mirror", submitted=False)
    print(f"scratch HEAD: {local_git(cwd, 'rev-parse', 'HEAD')[0]}")
    before = call(host, "git.diffIndex", params)
    print(f"before: {json.dumps(before)}")
    if not (before.get("branch") == branch and before.get("total") == 0 and "upstream" not in before
            and before.get("remote") == remote and before.get("defaultBranch") == base
            and before.get("aheadOfDefault", 0) >= 1 and before.get("headPushed") is False):
        raise Failed(f"the clone isn't a clean, unpushed {branch} without upstream, ahead of {base}, "
                     f"on remote {remote}", submitted=False)

    try:
        answer = input(f"The dev daemon must read this same clone, Git config and remote {remote} ({args.remote_url}). "
                       f"Push {branch} there and open a pull request into {base}? Type {CONFIRMATION}: ")
    except EOFError:
        answer = ""
    if answer != CONFIRMATION:
        raise Failed("not confirmed; nothing was submitted", submitted=False)

    # git.push is the first effect: from here every failure leaves the remote unproven.
    pushed = call(host, "git.push", params, submitted=True)
    print(f"git.push: {json.dumps(pushed)}")
    if pushed != {}:
        raise Failed(f"git.push answered {pushed}, not {{}}", submitted=True)
    after = call(host, "git.diffIndex", params, submitted=True)
    print(f"after push: {json.dumps(after)}")
    if not (after.get("upstream") == f"{remote}/{branch}" and after.get("ahead") == 0
            and after.get("headPushed") is True):
        raise Failed("the push left no upstream, or commits ahead of it", submitted=True)
    created = call(host, "git.prCreate",
                   {**params, "title": TITLE, "body": BODY, "base": base, "head": branch}, submitted=True)
    print(f"git.prCreate: {json.dumps(created)}")
    url = created.get("url", "")
    if not url.startswith("https://"):
        raise Failed(f"git.prCreate answered no https URL: {created}", submitted=True)
    listed = call(host, "git.prStatus", params, submitted=True)
    print(f"git.prStatus: {json.dumps(listed)}")
    pr = listed.get("pr") or {}
    if pr.get("url") != url or pr.get("state") != "open":
        raise Failed("git.prStatus doesn't show the new pull request as open", submitted=True)
    print(f"pull request: {url}")
    print("H-GIT-REAL: PASS")


if __name__ == "__main__":
    main()
