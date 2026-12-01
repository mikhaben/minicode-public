# H-GIT-REAL: push one scratch branch and open one pull request on a `dev` daemon

**Owner check, not approved or run.** Automated acceptance proves `git.push` against a local bare remote and `git.prCreate` against a fake `gh` (D116). It never shows that the owner's credentials, `gh` login and a real GitHub repository accept what the daemon sends. Record the owner's approval before executing this script. The approval names the `dev` namespace, the scratch clone, the one remote URL, the branch, the base and the run.

## What leaves the machine

Two effects, and the script undoes neither. `git.push` runs `git push -u <remote> HEAD` in the clone with whatever credentials the daemon's environment reaches; it never forces, mirrors or deletes (D75). `git.prCreate` runs `gh pr create --base <base> --head <branch>` with the daemon's `gh` login, so the pull request is visible to everyone who can see the repository, and GitHub may notify its watchers. Neither the script nor any Minicode API closes the pull request, deletes the branch or cleans the remote. The owner does that by hand.

## Scope and prerequisites

- An already-running Minicode `dev` daemon (never `prod`), built from the revision under check. The script doesn't start a daemon, install a service or bind a port; check `dev` port and data ownership as in [H-DEV-REAL](h-dev-real.md) before starting one by hand.
- A built `minicode-host` at an absolute path and Python 3.
- An owner-created scratch clone at an absolute path, with exactly one remote pointing at a disposable repository the owner owns. It is on a new branch made for this check, with a clean working tree, no upstream and at least one commit the remote's default branch lacks.

The script reads the clone with `/usr/bin/git` in the owner's shell environment and never contacts the remote. The daemon runs its own Git and `gh` with its own environment, so a different global Git config, `insteadOf` rewrite, credential helper, hook or `GH_REPO` there could change where the push or the pull request goes. Before approving, the owner confirms by hand that the daemon sees the same clone, Git config and remote, and records the answers to these:

| Prerequisite | How the owner checks it |
| --- | --- |
| The remote is disposable and owned by the owner | Read it on GitHub. |
| The branch doesn't exist on the remote yet | `git -C <clone> ls-remote --heads <url> <branch>` prints nothing, or look on GitHub. |
| The base is the remote's default branch | Read it on GitHub; the script only compares it with the clone's local view. |
| `gh` targets that repository | `gh auth status`, then `gh repo view --json nameWithOwner` in the clone. |
| The daemon can push without a prompt | The daemon sets `GIT_TERMINAL_PROMPT=0`, so a push that needs a password fails instead of asking. An SSH agent works only if the daemon inherited its socket. |

## Inspect safely first

[`h-git-real.py`](h-git-real.py) defaults to a **dry run**: it prints its plan and starts no process.

```sh
python3 docs/owner-checks/h-git-real.py --host /absolute/path/minicode-host --cwd /absolute/path/scratch \
  --remote-url git@github.com:OWNER/SCRATCH.git --branch h-git-real/YYYY-MM-DD --base main
```

## Execute only after current recorded approval

Run the same command with `--execute --approval-reference '<recorded owner approval locator>'`. Execution refuses an empty reference and any `MINICODE_TEST` value. The reference is printed locally and never sent to the daemon or GitHub.

1. Reads, no effect: `minicode-host --namespace dev status` says `running` for `dev`. The clone has exactly one remote. `git remote get-url --all` and `git remote get-url --push --all` each print exactly the approved URL and nothing else, with `insteadOf` and `pushInsteadOf` applied. `remote.<name>.mirror` isn't true.
2. `api call git.diffIndex` shows `branch` equal to `--branch`, `total` 0, no `upstream`, `remote` equal to that remote, `defaultBranch` equal to `--base`, `aheadOfDefault` at least 1 and `headPushed` false. A rerun after a push stops here, because the branch then has an upstream.
3. The owner confirms that the daemon reads this same clone, Git config and remote by typing `PUSH-AND-OPEN-PR`. Anything else stops the run before any effect.
4. **Effect:** `git.push` answers `{}`, and a second `git.diffIndex` shows `upstream` `<remote>/<branch>`, `ahead` 0 and `headPushed` true.
5. **Effect:** `git.prCreate` answers an `https://` URL.
6. `git.prStatus` reads back a pull request with that URL in state `open`.

Pass: the run prints each answer, `pull request: <url>` and `H-GIT-REAL: PASS`.

## Timeouts, errors and unknown outcomes

Each process the script starts, the local Git reads included, leads its own process group and is bounded by the owner-check ceiling of 600 s. Past it the script kills that group alone, reads what is left of the output for the 5 s cleanup policy, reaps the leader within another 5 s and prints the partial output. If a process outside the group still holds the output, or the leader isn't reaped in time, it says cleanup is incomplete instead of waiting. It never signals any other process. A command that can't start at all fails the same way as a timeout at that step.

Exit 1 means nothing was submitted: a read failed, a check refused, or the owner didn't confirm. Exit 3 means `git.push` was submitted, and every failure from then on is reported as unproven. Killing the CLI cancels nothing the daemon already admitted, so after a timeout or disconnect the push or the pull request may have happened, may still be running, or may fail later. A daemon error answer alone doesn't prove the remote is unchanged either: the script prints the `WireError` code, reason, `retryable` and `uncertain` fields as the daemon sent them, and says so when the daemon marked the error uncertain. The script retries nothing. After exit 3 the owner inspects the remote's branches and pull requests by hand, records what is there, and doesn't rerun; a new attempt needs a new branch and a new approval.

## Record

The exact command with the approval reference, `minicode-host` build, the printed `daemon` line and scratch `HEAD`, the URL, branch and base, the pull request URL and number, and the full output. Keep a failed output rather than retrying until green.

## Evidence and limits

| | Automated | H-GIT-REAL |
| --- | --- | --- |
| Push | `workspace::git::remotes::push_names_the_upstream_destination`, `push_refuses_a_mirror_remote_before_pushing`, `push_pull_and_sync_through_a_bare_remote`: a local bare remote | A real remote and credentials |
| Pull request | `workspace::github::pr_create_passes_the_body_through_a_private_file_and_removes_it`, `a_missing_gh_is_unavailable`, `pr_status_prefers_the_open_pull_request_and_failures_are_none`: a fake `gh` | The daemon's `gh` and a real repository |
| Script interlocks | `python3 -I docs/owner-checks/h-git-real_test.py`: every process, kill and wait mocked | Not applicable |

The interlock test covers the dry run, the approval and test-mode refusals, relative paths, an extra fetch or push URL, a different URL, two remotes and a mirror refused before any daemon method, a clone that isn't ready (a rerun after a push included), the confirmation, a timed-out or failed effect reported as unproven without a retry, the success order, and what the bounded runner asks the OS on a timeout. No test kills a live process tree.

A pass says one branch was pushed and one pull request opened and read back with this build, this account and this remote. It says nothing about other remotes or accounts, `git.pull`, `git.sync` or a fork's `owner:branch` head. The clone, the branch and the pull request stay after the run.
