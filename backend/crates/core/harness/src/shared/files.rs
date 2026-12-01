use std::io::{self, Read};
use std::path::Path;

use minicode_kernel::{
    LimitExceeded,
    error::{BackendError, ErrorCode},
};

pub const MAX_EXTERNAL_FILE_BYTES: u64 = super::jsonl::HARNESS_LINE_BYTES as u64;

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    LimitExceeded(#[from] LimitExceeded),
}

impl ReadError {
    pub fn backend(self, path: &Path) -> BackendError {
        match self {
            Self::LimitExceeded(limit) => {
                BackendError::limit(limit, &format!("cannot read {}:", path.display()))
            }
            Self::Io(error) => BackendError::new(
                ErrorCode::Internal,
                format!("cannot read {}: {error}", path.display()),
            ),
        }
    }

    pub fn harness(self, name: &str) -> crate::api::HarnessError {
        match self {
            Self::LimitExceeded(limit) => crate::api::HarnessError::LimitExceeded(limit),
            Self::Io(error) => crate::api::HarnessError::Failed {
                message: format!("attachment {name} is unreadable: {error}"),
            },
        }
    }
}

pub fn read_bounded(path: &Path, name: &'static str, cap: u64) -> Result<Vec<u8>, ReadError> {
    let mut bytes = Vec::new();
    minicode_platform::fs::open_regular_nonblocking(path)?
        .take(cap.saturating_add(1))
        .read_to_end(&mut bytes)?;
    let actual = bytes.len() as u64;
    if actual > cap {
        return Err(LimitExceeded {
            name,
            limit: cap,
            actual,
        }
        .into());
    }
    Ok(bytes)
}

pub fn read_external(path: &Path) -> Result<Vec<u8>, ReadError> {
    read_bounded(path, "harness_file_bytes", MAX_EXTERNAL_FILE_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_reads_validate_the_handle_and_report_actual_cap_plus_one() {
        let dir = tempfile::tempdir().expect("root");
        let file = dir.path().join("config");
        std::fs::write(&file, b"12345").expect("file");
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&file, &link).expect("link");
        assert_eq!(
            read_bounded(&link, "fixture_bytes", 5).expect("regular symlink"),
            b"12345"
        );
        let error = read_bounded(&link, "fixture_bytes", 3).expect_err("cap");
        assert!(
            matches!(&error, ReadError::LimitExceeded(limit) if limit.name == "fixture_bytes" && limit.limit == 3 && limit.actual == 4)
        );
        assert!(matches!(
            error.harness("config"),
            crate::api::HarnessError::LimitExceeded(_)
        ));
        let fifo = dir.path().join("fifo");
        assert!(
            std::process::Command::new("/usr/bin/mkfifo")
                .arg(&fifo)
                .status()
                .expect("mkfifo")
                .success()
        );
        assert!(matches!(read_external(&fifo), Err(ReadError::Io(_))));
        assert!(matches!(read_external(dir.path()), Err(ReadError::Io(_))));
    }
}
