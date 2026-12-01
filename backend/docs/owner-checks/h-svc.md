# H-SVC: the real login service

Owner-only check of the [login-service contract](../protocol.md#the-login-service). It installs a payload as the real login service, interrupts work only when explicitly confirmed, and preserves daemon data on uninstall. Do not run it without the owner's approval.

## Read this first

Install can replace another program's registration for `com.minicode.host` on macOS or `minicode-host.service` on Linux. It uses the production directory `~/.minicode/prod` and port 3784. The owner approves the registration replacement, production-data access and port use before this check. Linux also requires the [lingering policy](../../../DEV.md#install-on-linux).

Run backend commands from `backend/`; use the binary from the payload under test. Never substitute these real-service steps for the isolated tests.

## What it proves

| Step | Pass |
| --- | --- |
| Build a payload with `cargo xtask payload`. | Payload validation succeeds and reports its build id. |
| Run `target/host-payload/<target>/minicode-host service install`. | Exit 0; `state` is `running`, `installed` and `loaded` are true, and `runningBuild.buildId` equals the payload's id. |
| Install that same build again. | Exit 0; the same daemon pid remains, and `lastGoodBuildId` names it. |
| Start a long turn, build a newer payload and run its `service install --replace-other-generation`. | Refuses `running_work`; the daemon pid and `current/version.json` stay unchanged. Once work ends, the install succeeds and the running build and active version agree. |
| Run `service stop`, reopen each desktop, and attempt an SSH bridge. | `server/stop-request` exists; both desktops remain stopped and the bridge refuses `stopped`. Run `service start --clear-stop`: the request disappears and the same installed build runs. |
| Read `service status`. | It describes the five-state contract, installed/running build and latest install outcome without a second source of lifecycle state. |
| Stop the unit through its manager, hold 3784 with another process, and run `service install`. | Refuses `port_in_use`; `current/version.json` and the launcher are unchanged. Release the port before proceeding. |
| While the service runs, use `minicode-host --data-dir /tmp/h-svc-other service install`. | Refuses `service_other_data_dir`; daemon pid, unit file and `current/version.json` remain unchanged. |
| Run `service uninstall`. | The daemon and login service stop; the production directory, including runtime and Stop records, stays on disk. |

## Unknowns this check settles

The check exercises the real service manager's load/unload behavior, the macOS GUI domain when accessed through SSH, Linux user-manager availability and the lingering requirement. The unit's presence alone is not proof: verify the running build and held daemon lock through status.
