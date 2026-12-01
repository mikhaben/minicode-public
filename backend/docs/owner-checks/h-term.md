# H-TERM: a real login shell on an existing `dev` daemon

**Owner check, not approved or run.** Automated acceptance runs only the Rust fake shell (D126); it never proves the owner's login shell starts, prints its prompt or ends cleanly. Record the owner's approval before executing this script. The approval names the daemon namespace, the scratch folder and the run.

## Scope and prerequisites

- An already-running Minicode `dev` daemon (never `prod`), built from the revision under check. The script doesn't start a daemon, install a service or bind a port; check `dev` port and data ownership as in [H-DEV-REAL](h-dev-real.md) before starting one by hand.
- A built `minicode-host` at an absolute path, Python 3, and an owner-created scratch folder the shell starts in.
- Real effects: the daemon starts the owner's login shell, which reads the owner's shell profile. The only line typed into it is `printf 'H_TERM_PATH=%s\n' "$PATH"`.

## Inspect safely first

[`h-term.py`](h-term.py) defaults to a **dry run**: it prints its plan and makes no call.

```sh
python3 docs/owner-checks/h-term.py --host /absolute/path/minicode-host --cwd /absolute/path/scratch
```

## Execute only after current recorded approval

Run the same command with `--execute --approval-reference '<recorded owner approval locator>'`. Execution refuses `MINICODE_TEST=1`. Each step has the owner-check ceiling of 600 s, and every `api sub` process is terminated and reaped. The fake-safe interlock and typed-input checks are `python3 -I docs/owner-checks/h-term_test.py`; they mock every process and never run the daemon.

The script creates an 80 × 24 terminal without naming a shell, so the daemon looks up the owner's login shell. A fresh `api sub terminal` reads the snapshot and its replay, then the shell's first output (its prompt) as live output from the snapshot's `end`, and disconnects. `terminals.status` must say `running`, and `terminals.resize` to 100 × 30 must answer that size. A second `api sub` reconnects with the cursor after the prompt and must get a snapshot at that offset with no replay. A third, `api sub … --input-stdin` from the same cursor, types the `printf` line and reads the login shell's `PATH` from the stream. A fourth, watching from that cursor, sees the exit event after `terminals.kill`. Any failure kills the terminal.

Pass: the run prints the prompt, `resumed at <cursor>`, `PATH: <the login shell's PATH>`, the exit and `H-TERM: PASS`. Record the command, built revision, shell, approval locator and the output. Keep a failed output rather than retrying until green.
