use std::fs::File;
use tokio_util::sync::CancellationToken;

use minicode_kernel::build_order::BuildOrder;
use minicode_kernel::error::{BackendError, ErrorCode};
pub(crate) use minicode_platform::payload::members;
use minicode_platform::payload::{
    APP_BUNDLE, HOME_ROOT, HOST_DATA_DIR as REMOTE_BASE, HOST_FILE, HOST_PRODUCT, HOST_STATE_DIRS,
    HOST_STATE_FILES, VERSION,
};
use minicode_platform::service::shell_quote;

const PROBE_MARKER: &str = "minicode-setup-probe:1";
const INSTALLED_BEGIN: &str = "minicode-setup-installed-begin";
const INSTALLED_END: &str = "minicode-setup-installed-end";
const LAUNCHER_PRESENT: &str = "minicode-setup-launcher:1";

pub(crate) const INSTALLING_MARKER: &str = "minicode-setup: installing";

pub struct PreparedArchive {
    pub file: File,
    pub target: String,
    pub build_id: String,
}

pub trait PayloadSource: Send + Sync {
    fn build_id(&self) -> Result<String, BackendError>;

    fn order(&self) -> BuildOrder;

    fn prepare(
        &self,
        target: &str,
        cancel: &CancellationToken,
    ) -> Result<PreparedArchive, BackendError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Probed {
    pub target: String,
    pub installed_build: Option<String>,
    pub launcher: bool,
}

pub fn probe_script() -> String {
    format!(
        "{preamble}\
         printf '%s\\n' {marker}\n\
         uname -sm\n\
         RUNTIME=\"$BASE/current\"\n\
         if [ -f \"$RUNTIME/{VERSION}\" ] && [ ! -L \"$RUNTIME/{VERSION}\" ]; then\n\
         printf '\\n%s\\n' {begin}\n\
         cat \"$RUNTIME/{VERSION}\"\n\
         printf '\\n%s\\n' {end}\n\
         fi\n\
         if [ -e \"$BASE/bin/{HOST_FILE}\" ] || [ -L \"$BASE/bin/{HOST_FILE}\" ]; then\n\
         public_launcher\n\
         printf '%s\\n' {launcher}\n\
         fi\n",
        preamble = preamble(),
        marker = shell_quote(PROBE_MARKER),
        begin = shell_quote(INSTALLED_BEGIN),
        end = shell_quote(INSTALLED_END),
        launcher = shell_quote(LAUNCHER_PRESENT),
    )
}

pub(crate) fn parse_probe(stdout: &[u8]) -> Result<Probed, BackendError> {
    let text = String::from_utf8_lossy(stdout);
    let mut lines = text.lines().skip_while(|line| line.trim() != PROBE_MARKER);
    let unreadable = || {
        BackendError::new(
            ErrorCode::Unavailable,
            "The remote machine's shell didn't print what Minicode Host asked for",
        )
        .with_reason("probe_unreadable")
    };
    if lines.next().is_none() {
        return Err(unreadable());
    }
    let uname = lines.next().ok_or_else(unreadable)?;
    let mut words = uname.split_whitespace();
    let (Some(system), Some(machine)) = (words.next(), words.next()) else {
        return Err(unreadable());
    };
    let target = minicode_platform::payload::target_for_platform(system, machine)?;
    let rest: Vec<&str> = lines.collect();
    let installed_build = rest
        .iter()
        .position(|line| line.trim() == INSTALLED_BEGIN)
        .and_then(|begin| {
            let end = rest[begin + 1..]
                .iter()
                .position(|line| line.trim() == INSTALLED_END)?;
            let json = rest[begin + 1..begin + 1 + end].join("\n");
            let value: serde_json::Value = serde_json::from_str(json.trim()).ok()?;
            value
                .get("buildId")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        });
    let launcher = rest.iter().any(|line| line.trim() == LAUNCHER_PRESENT);
    Ok(Probed {
        target: target.name.to_owned(),
        installed_build,
        launcher,
    })
}

pub(crate) fn stage_path(stage: &str) -> String {
    format!("~/{REMOTE_BASE}/{stage}")
}

fn preamble() -> String {
    format!(
        "set -eu\n\
         umask 077\n\
         LC_ALL=C\n\
         export LC_ALL\n\
         fail() {{ printf 'minicode-setup: %s\\n' \"$1\" >&2; exit 1; }}\n\
         HOME_PHYSICAL=$(CDPATH= cd -- \"$HOME\" && pwd -P) || fail 'cannot resolve the remote home'\n\
         BASE=\"$HOME_PHYSICAL/{REMOTE_BASE}\"\n\
         state_dir() {{\n\
         [ ! -L \"$1\" ] || fail \"$1 is a symbolic link\"\n\
         [ ! -e \"$1\" ] || [ -d \"$1\" ] || fail \"$1 is not a directory\"\n\
         }}\n\
         state_dir \"$HOME_PHYSICAL/{HOME_ROOT}\"\n\
         state_dir \"$BASE\"\n\
         for PART in {dirs}; do state_dir \"$BASE/$PART\"; done\n\
         for PART in {files}; do\n\
         FILE=\"$BASE/$PART\"\n\
         [ ! -L \"$FILE\" ] && {{ [ ! -e \"$FILE\" ] || [ -f \"$FILE\" ]; }} || fail \"$FILE is not a real regular file\"\n\
         done\n\
         DB=\"$BASE/db/host.db\"\n\
         if [ -s \"$DB\" ]; then\n\
         APP_ID=$(od -An -j 68 -N 4 -t x1 \"$DB\" 2>/dev/null | tr -d '[:space:]')\n\
         [ \"$APP_ID\" = 4d435042 ] || fail 'the remote database is not Minicode Public'\n\
         command -v sqlite3 >/dev/null 2>&1 || fail 'cannot classify the remote database without sqlite3; no files were changed'\n\
         DB_URI=$(printf '%s' \"$DB\" | od -An -v -t x1 | awk '{{for (i=1; i<=NF; i++) printf \"%%%s\", $i}}')\n\
         VERIFIED=$(sqlite3 -batch -bail -noheader -init /dev/null -readonly \"file:$DB_URI?immutable=1\" 'PRAGMA application_id; PRAGMA quick_check(1);' 2>/dev/null) || fail 'cannot classify the remote database as readable SQLite'\n\
         [ \"$VERIFIED\" = \"$(printf '%s\\n' 1296257090 ok)\" ] || fail 'cannot classify the remote database as intact Minicode Public SQLite'\n\
         elif [ -e \"$DB-wal\" ] || [ -L \"$DB-wal\" ]; then\n\
         fail 'the remote database has an unclassified write-ahead log'\n\
         fi\n\
         public_launcher() {{\n\
         case \"$(uname -sm)\" in\n\
         'Darwin arm64') TARGET=darwin-arm64 ;;\n\
         'Linux aarch64'|'Linux arm64') TARGET=linux-arm64 ;;\n\
         'Linux x86_64') TARGET=linux-x64 ;;\n\
         *) fail 'no Minicode Public launcher is available for this platform' ;;\n\
         esac\n\
         MEMBER=\"$TARGET/{HOST_FILE}\"\n\
         [ -d \"$BASE/current/$TARGET\" ] && [ ! -L \"$BASE/current/$TARGET\" ] || fail 'the public runtime target is missing or symbolic'\n\
         if [ \"$TARGET\" = darwin-arm64 ] && [ -e \"$BASE/current/$TARGET/{APP_BUNDLE}\" ]; then\n\
         for DIR in '{APP_BUNDLE}' '{APP_BUNDLE}/Contents' '{APP_BUNDLE}/Contents/MacOS'; do\n\
         [ -d \"$BASE/current/$TARGET/$DIR\" ] && [ ! -L \"$BASE/current/$TARGET/$DIR\" ] || fail 'the public runtime bundle contains a symbolic directory'\n\
         done\n\
         MEMBER=\"$TARGET/{APP_BUNDLE}/Contents/MacOS/{HOST_FILE}\"\n\
         fi\n\
         EXECUTABLE=\"$BASE/current/$MEMBER\"\n\
         [ -f \"$EXECUTABLE\" ] && [ ! -L \"$EXECUTABLE\" ] && [ -x \"$EXECUTABLE\" ] || fail 'the public runtime executable is missing or symbolic'\n\
         grep -aqF {product} \"$EXECUTABLE\" || fail 'the installed daemon is not Minicode Public'\n\
         LAUNCHER=\"$BASE/bin/{HOST_FILE}\"\n\
         [ -f \"$LAUNCHER\" ] && [ ! -L \"$LAUNCHER\" ] && [ -x \"$LAUNCHER\" ] || fail 'the public launcher is missing or symbolic'\n\
         printf '%s\\n' '#!/bin/sh' 'set -eu' 'BASE=$(CDPATH= cd -- \"$(dirname -- \"$0\")/..\" && pwd)' \"exec \\\"\\$BASE/current/$MEMBER\\\" \\\"\\$@\\\"\" | cmp -s \"$LAUNCHER\" - || fail 'the installed launcher is not Minicode Public'\n\
         }}\n",
        product = shell_quote(HOST_PRODUCT),
        dirs = HOST_STATE_DIRS.join(" "),
        files = HOST_STATE_FILES.join(" "),
    )
}

pub(crate) fn bridge_script() -> String {
    format!(
        "{preamble}public_launcher\nexec \"$EXECUTABLE\" bridge\n",
        preamble = preamble()
    )
}

pub(crate) fn installed_script(build_id: &str, user: bool, expected: Option<&str>) -> String {
    format!(
        "{preamble}\
         printf '%s\\n' {marker} >&2\n\
         public_launcher\n\
         exec \"$EXECUTABLE\" service install --expect-build {build} {flags}\n",
        preamble = preamble(),
        marker = shell_quote(INSTALLING_MARKER),
        build = shell_quote(build_id),
        flags = install_flags(user, expected),
    )
}

pub(crate) fn receiver_script(
    target: &str,
    build_id: &str,
    stage: &str,
    user: bool,
    expected: Option<&str>,
) -> String {
    let members = members(target);
    let count = members.len();
    let names: Vec<String> = members.iter().map(|name| shell_quote(name)).collect();
    let names = names.join(" ");
    let prepare_base = if expected.is_some() {
        String::new()
    } else {
        format!(
            "mkdir -p \"$BASE\"\n\
         [ ! -L \"$BASE\" ] || fail 'the data directory ~/{REMOTE_BASE} is a symbolic link'\n\
         chmod 700 \"$BASE\"\n"
        )
    };
    format!(
        "{preamble}\
         unset TAR_OPTIONS TAR_READER_OPTIONS TAR_WRITER_OPTIONS TAPE\n\
         {prepare_base}\
         STAGE=\"$BASE/\"{stage}\n\
         mkdir \"$STAGE\"\n\
         trap 'rm -rf \"$STAGE\"' EXIT\n\
         trap 'exit 129' HUP\n\
         trap 'exit 130' INT\n\
         trap 'exit 143' TERM\n\
         mkdir \"$STAGE/scratch\" \"$STAGE/payload\"\n\
         ARCHIVE=\"$STAGE/scratch/payload.tar\"\n\
         cat > \"$ARCHIVE\"\n\
         if tar --version 2>/dev/null | head -n 1 | grep -q 'GNU tar'; then\n\
         TAR=gnu\n\
         elif tar --version 2>/dev/null | head -n 1 | grep -q 'bsdtar'; then\n\
         TAR=bsd\n\
         else\n\
         fail 'the remote tar is neither GNU tar nor bsdtar; install one of them and set the machine up again'\n\
         fi\n\
         if [ \"$TAR\" = gnu ]; then\n\
         tar --quoting-style=escape -tf \"$ARCHIVE\" > \"$STAGE/scratch/names\"\n\
         tar --quoting-style=escape -tvf \"$ARCHIVE\" > \"$STAGE/scratch/verbose\"\n\
         else\n\
         tar -tf \"$ARCHIVE\" > \"$STAGE/scratch/names\"\n\
         tar -tvf \"$ARCHIVE\" > \"$STAGE/scratch/verbose\"\n\
         fi\n\
         printf '%s\\n' {names} | sort > \"$STAGE/scratch/expected\"\n\
         sort \"$STAGE/scratch/names\" > \"$STAGE/scratch/listed\"\n\
         cmp -s \"$STAGE/scratch/expected\" \"$STAGE/scratch/listed\" || fail 'the uploaded archive does not hold exactly the payload files'\n\
         ENTRIES=$(grep -c '' \"$STAGE/scratch/verbose\" || true)\n\
         [ \"$ENTRIES\" = {count} ] || fail 'the uploaded archive does not hold exactly {count} entries'\n\
         if grep -q -v '^-' \"$STAGE/scratch/verbose\"; then fail 'the uploaded archive holds an entry that is not a regular file'; fi\n\
         if grep -q -e ' link to ' -e ' -> ' \"$STAGE/scratch/verbose\"; then fail 'the uploaded archive holds a link'; fi\n\
         tar -x --no-same-owner --no-same-permissions -f \"$ARCHIVE\" -C \"$STAGE/payload\" {names}\n\
         rm -rf \"$STAGE/scratch\"\n\
         for DIR in \"$STAGE/payload\" \"$STAGE/payload/\"{target_dir}; do\n\
         if [ -L \"$DIR\" ] || [ ! -d \"$DIR\" ]; then fail 'the uploaded payload is missing a folder'; fi\n\
         done\n\
         for NAME in {names}; do\n\
         if [ -L \"$STAGE/payload/$NAME\" ] || [ ! -f \"$STAGE/payload/$NAME\" ]; then fail \"the uploaded $NAME is not a regular file\"; fi\n\
         done\n\
         grep -aqF {product} \"$STAGE/payload/\"{host} || fail 'the uploaded daemon is not Minicode Public'\n\
         printf '%s\\n' {marker} >&2\n\
         STATUS=0\n\
         \"$STAGE/payload/\"{host} service install --expect-build {build} {flags} || STATUS=$?\n\
         exit \"$STATUS\"\n",
        preamble = preamble(),
        stage = shell_quote(stage),
        names = names,
        target_dir = shell_quote(target),
        marker = shell_quote(INSTALLING_MARKER),
        host = shell_quote(&format!("{target}/{HOST_FILE}")),
        product = shell_quote(HOST_PRODUCT),
        build = shell_quote(build_id),
        flags = install_flags(user, expected),
    )
}

fn install_flags(user: bool, expected: Option<&str>) -> String {
    let flags = if user {
        "--replace-other-generation --interrupt-work --allow-unordered"
    } else {
        "--replace-other-generation"
    };
    expected.map_or_else(
        || flags.to_owned(),
        |id| format!("{flags} --expect-environment {}", shell_quote(id)),
    )
}

pub(crate) fn remote_error(stderr: &str) -> Option<BackendError> {
    stderr
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<BackendError>(line.trim()).ok())
}

pub(crate) fn reached_install(stderr: &str) -> bool {
    stderr.lines().any(|line| line.trim() == INSTALLING_MARKER)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_existing_public_database_without_a_reader_refuses_before_mutation() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let home =
            std::env::temp_dir().join(format!("public-ssh-readable%?-{}", uuid::Uuid::new_v4()));
        let tools = home.join("tools");
        let base = home.join(REMOTE_BASE);
        let db = base.join("db/host.db");
        std::fs::create_dir_all(base.join("db")).unwrap();
        std::fs::create_dir(&tools).unwrap();
        std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o755)).unwrap();
        let connection = rusqlite::Connection::open(&db).unwrap();
        connection.execute_batch("PRAGMA application_id=1296257090; CREATE TABLE proof (value INTEGER); INSERT INTO proof VALUES (7);").unwrap();
        drop(connection);
        let bytes = std::fs::read(&db).unwrap();
        for tool in ["od", "tr"] {
            symlink(format!("/usr/bin/{tool}"), tools.join(tool)).unwrap();
        }
        let run = |path: &std::path::Path, script: String| {
            std::process::Command::new("/bin/sh")
                .env_clear()
                .env("HOME", &home)
                .env("PATH", path)
                .stdin(std::process::Stdio::null())
                .args(["-c", &script])
                .output()
                .unwrap()
        };
        let refusal = run(
            &tools,
            receiver_script("linux-x64", "synthetic", ".payload-test", false, None),
        );
        #[cfg(target_os = "macos")]
        let probe = run(std::path::Path::new("/usr/bin:/bin"), probe_script());
        let mode = std::fs::metadata(&base).unwrap().permissions().mode() & 0o777;
        let unchanged = std::fs::read(&db).unwrap() == bytes
            && std::fs::read_dir(base.join("db")).unwrap().count() == 1
            && !base.join(".payload-test").exists();
        std::fs::remove_dir_all(home).unwrap();
        assert!(!refusal.status.success());
        assert!(
            String::from_utf8_lossy(&refusal.stderr).contains("without sqlite3"),
            "{refusal:?}"
        );
        #[cfg(target_os = "macos")]
        assert!(
            probe.status.success() && String::from_utf8_lossy(&probe.stdout).contains(PROBE_MARKER),
            "{probe:?}"
        );
        assert_eq!(mode, 0o755);
        assert!(unchanged);
    }

    #[test]
    fn remote_preflight_refuses_owned_path_aliases_and_truncated_databases_before_staging() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        for invalid in ["logs/service.log", "server", "agent-cli", "database"] {
            let home =
                std::env::temp_dir().join(format!("public-ssh-preflight-{}", uuid::Uuid::new_v4()));
            let base = home.join(REMOTE_BASE);
            let private = home.join(".minicode/prod");
            std::fs::create_dir_all(base.join("db")).unwrap();
            std::fs::create_dir_all(&private).unwrap();
            std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o755)).unwrap();
            let reason = if invalid == "database" {
                let mut header = [0; 100];
                header[..16].copy_from_slice(b"SQLite format 3\0");
                header[68..72].copy_from_slice(b"MCPB");
                std::fs::write(base.join("db/host.db"), header).unwrap();
                "cannot classify the remote database"
            } else if invalid == "logs/service.log" {
                std::fs::create_dir_all(base.join("logs")).unwrap();
                std::fs::write(private.join("service.log"), b"private log").unwrap();
                std::fs::set_permissions(
                    private.join("service.log"),
                    std::fs::Permissions::from_mode(0o640),
                )
                .unwrap();
                symlink(private.join("service.log"), base.join(invalid)).unwrap();
                "not a real regular file"
            } else {
                symlink(&private, base.join(invalid)).unwrap();
                "symbolic link"
            };
            let outcomes = [
                probe_script(),
                bridge_script(),
                receiver_script("linux-x64", "synthetic", ".payload-test", false, None),
            ]
            .map(|script| {
                std::process::Command::new("/bin/sh")
                    .env_clear()
                    .env("HOME", &home)
                    .env("PATH", "/usr/bin:/bin")
                    .stdin(std::process::Stdio::null())
                    .args(["-c", &script])
                    .output()
                    .unwrap()
            });
            let mode = std::fs::metadata(&base).unwrap().permissions().mode() & 0o777;
            let no_stage = !base.join(".payload-test").exists();
            let no_private_effect = if invalid == "logs/service.log" {
                std::fs::read(private.join("service.log")).unwrap() == b"private log"
                    && std::fs::metadata(private.join("service.log"))
                        .unwrap()
                        .permissions()
                        .mode()
                        & 0o777
                        == 0o640
            } else {
                std::fs::read_dir(private).unwrap().next().is_none()
            };
            std::fs::remove_dir_all(home).unwrap();
            assert_eq!(mode, 0o755, "{invalid}");
            for output in outcomes {
                assert!(!output.status.success(), "{invalid}");
                assert!(
                    String::from_utf8_lossy(&output.stderr).contains(reason),
                    "{invalid}: {:?}",
                    output
                );
                assert!(!reached_install(&String::from_utf8_lossy(&output.stderr)));
            }
            assert!(no_stage && no_private_effect);
        }
    }

    #[test]
    fn a_symlinked_public_home_parent_refuses_probe_bridge_and_stage_without_effects() {
        let temp = std::env::temp_dir().join(format!("public-ssh-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&temp).unwrap();
        let home = temp.join("home");
        let private = home.join(".minicode");
        std::fs::create_dir_all(private.join("prod")).unwrap();
        std::os::unix::fs::symlink(&private, home.join(HOME_ROOT)).unwrap();
        let outcomes = [
            probe_script(),
            bridge_script(),
            receiver_script("linux-x64", "synthetic", ".payload-test", false, None),
        ]
        .map(|script| {
            std::process::Command::new("/bin/sh")
                .env_clear()
                .env("HOME", &home)
                .env("PATH", "/usr/bin:/bin")
                .args(["-c", &script])
                .output()
        });
        let untouched = std::fs::read_dir(private.join("prod")).unwrap().count() == 0;
        std::fs::remove_dir_all(temp).unwrap();
        for result in outcomes {
            let result = result.unwrap();
            assert!(!result.status.success());
            assert!(String::from_utf8_lossy(&result.stderr).contains("symbolic link"));
        }
        assert!(untouched);
    }

    #[test]
    fn a_relocated_private_database_refuses_staging_and_bridge_before_execution() {
        let home = std::env::temp_dir().join(format!("public-ssh-db-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&home).unwrap();
        let base = home.join(REMOTE_BASE);
        std::fs::create_dir_all(base.join("db")).unwrap();
        let db = base.join("db/host.db");
        let mut header = [0; 100];
        header[..16].copy_from_slice(b"SQLite format 3\0");
        header[68..72].copy_from_slice(b"MCOD");
        std::fs::write(&db, header).unwrap();
        let results = [
            bridge_script(),
            receiver_script("linux-x64", "synthetic", ".payload-test", false, None),
        ]
        .map(|script| {
            std::process::Command::new("/bin/sh")
                .env_clear()
                .env("HOME", &home)
                .env("PATH", "/usr/bin:/bin")
                .stdin(std::process::Stdio::null())
                .args(["-c", &script])
                .output()
        });
        let unchanged = std::fs::read(&db).unwrap() == header;
        let no_stage = !base.join(".payload-test").exists();
        std::fs::remove_dir_all(home).unwrap();
        for result in results {
            let result = result.unwrap();
            assert!(!result.status.success());
            assert!(
                String::from_utf8_lossy(&result.stderr)
                    .contains("remote database is not Minicode Public")
            );
        }
        assert!(unchanged && no_stage);
    }

    #[test]
    fn intel_mac_probe_is_unsupported() {
        for machine in ["x86_64", "amd64"] {
            let error =
                parse_probe(format!("minicode-setup-probe:1\nDarwin {machine}\n").as_bytes())
                    .unwrap_err();
            assert_eq!(error.code, ErrorCode::Unsupported);
            assert_eq!(error.reason.as_deref(), Some("platform_unsupported"));
            assert!(error.message.contains(&format!("Darwin-{machine}")));
            assert!(
                error
                    .message
                    .contains("darwin-arm64, linux-x64, linux-arm64")
            );
        }
    }
}
