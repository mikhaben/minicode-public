# H-DEV-REAL: one real Claude Code turn on a `dev` daemon

Owner check for phase 1 (root Validation, D79, D94). It drives one real Claude Code turn through `minicode-host`'s socket with the `minicode-host api` commands: a scratch project, a Claude session, one prompt, the session followed until it settles. Not approved; report it as not run until the owner approves and runs it.

What it touches: the owner's built `minicode-host`, the `dev` namespace (port 3785, data dir `~/.minicode/dev`), the real `claude` CLI on the login `PATH` with its real login, and one new Claude Code conversation for a scratch folder under `/tmp`. Nothing else in `~/.claude` changes, and the Node host is not involved.

## Precondition (D100)

The `dev` port 3785 and the data dir `~/.minicode/dev` must be free: the Node host's dev daemon is stopped, and the folder is absent or was created by `minicode-host`. Otherwise `start` exits 78 naming the held port (`port_in_use`) or the foreign database (`foreign_database`). The script's first step checks both and stops with that message before anything starts.

It also needs `python3` (Xcode's command-line tools ship it), `lsof` and `sqlite3`, which macOS ships.

## Run

Build the daemon, save the script below as `/tmp/h-dev-real.sh`, then run it with the binary's path:

```sh
cargo build --release --locked && bash /tmp/h-dev-real.sh "$PWD/target/release/minicode-host"
```

```bash
#!/bin/bash
# H-DEV-REAL: one real Claude Code turn through a `dev` minicode-host (D79, D94).
set -euo pipefail
HOST=${1:?usage: h-dev-real.sh <path to minicode-host>}
DATA="$HOME/.minicode/dev"
PORT=3785
# The store's application_id, "MCOD" (root §7).
MINICODE_DB=1296256836

# 1. The dev port and data dir are free (D100).
if lsof -nP -iTCP:"$PORT" -sTCP:LISTEN >/dev/null 2>&1; then
  echo "H-DEV-REAL: port $PORT is held by another process; stop it (the Node host's dev daemon?) and run again" >&2
  exit 78
fi
if [ -e "$DATA" ]; then
  found=$(sqlite3 "$DATA/db/host.db" 'PRAGMA application_id' 2>/dev/null || echo none)
  if [ "$found" != "$MINICODE_DB" ]; then
    echo "H-DEV-REAL: $DATA holds no minicode-host database (application_id: $found); move it away and run again" >&2
    exit 78
  fi
fi

# 2. Start the dev daemon; stop it however the script ends.
"$HOST" start --namespace dev
trap '"$HOST" stop --namespace dev >/dev/null 2>&1 || true' EXIT
api() { "$HOST" --namespace dev api "$@"; }
field() { python3 -c "import json, sys; print(json.load(sys.stdin)['$1'])"; }

# 3. A scratch project, a Claude session and one prompt.
WORK=$(mktemp -d /tmp/h-dev-real.XXXXXX)
project=$(api call projects.open "{\"cwd\": \"$WORK\"}" | field id)
session=$(api call sessions.create "{\"projectId\": \"$project\", \"harness\": \"claude\", \
  \"model\": \"claude:sonnet-5\", \"runtimeMode\": \"supervised\"}" | field sessionId)
api call sessions.send "{\"sessionId\": \"$session\", \"text\": \"Reply with the single word: pong\"}" >/dev/null

# 4. Follow the session until it is idle, then print the answer. Pass: an answer, the session
#    idle, no error block. The follower gives up after 600 s, a policy ceiling far above one short
#    turn.
python3 - "$HOST" "$session" <<'PY'
import json, subprocess, sys, threading

host, session = sys.argv[1], sys.argv[2]
sub = subprocess.Popen([host, "--namespace", "dev", "api", "sub", "session",
                        json.dumps({"sessionId": session})], stdout=subprocess.PIPE, text=True)
# Ends the subscription after 600 s, so a turn that never settles fails the check.
timer = threading.Timer(600, sub.terminate)
timer.daemon = True
timer.start()
value, streamed = None, False
try:
    for line in sub.stdout:
        sync = json.loads(line)["data"]
        if sync["kind"] == "snapshot":
            value = sync["value"]
        elif sync["kind"] == "delta":
            blocks = {block["id"]: block for block in value["session"]["blocks"]}
            blocks.update({block["id"]: block for block in sync["blocks"]})
            value = sync["value"]
            value["session"]["blocks"] = [blocks[id] for id in sync["blockIds"]]
        blocks = value["session"]["blocks"]
        streamed = streamed or any(b["role"] == "assistant" and b.get("streaming") for b in blocks)
        replied = any(b["role"] == "assistant" for b in blocks)
        errors = [b["text"] for b in blocks if b["role"] == "system" and b.get("notice") == "error"]
        if value["status"] == "idle" and (replied or errors):
            answer = "".join(b["text"] for b in blocks if b["role"] == "assistant")
            print(f"answer: {answer!r}")
            print(f"streamed while running: {'yes' if streamed else 'not observed'}")
            if errors or not answer:
                print(f"H-DEV-REAL: FAIL, error blocks: {errors}")
                sys.exit(1)
            print("H-DEV-REAL: PASS")
            sys.exit(0)
    print("H-DEV-REAL: FAIL, the session did not settle within 600 s, or its subscription ended")
    sys.exit(1)
finally:
    sub.terminate()
PY
```

## Pass

The script prints the answer and `H-DEV-REAL: PASS`: the answer streamed into the transcript, the session settled idle, and no error block appeared. `streamed while running` reports whether a still-streaming reply was seen between two saves; a short answer can arrive in one save, so it's informational.

Afterwards the scratch folder under `/tmp` and `~/.minicode/dev` stay for inspection; remove them by hand when done.
