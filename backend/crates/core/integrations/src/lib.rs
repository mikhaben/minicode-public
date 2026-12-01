pub mod claude;
pub mod codex;
pub mod opencode;
pub mod pi;

#[cfg(test)]
mod test_helpers {
    pub(crate) fn rooted(name: &str, run: impl FnOnce(&std::path::Path)) {
        if std::env::var_os("TA_ROOTED").is_some() {
            run(&minicode_kernel::testing::test_root().expect("test root"));
            return;
        }
        let root = tempfile::tempdir().expect("root");
        let home = root.path().join("home");
        std::fs::create_dir(&home).expect("home");
        let result = std::process::Command::new(std::env::current_exe().expect("test binary"))
            .args(["--exact", name, "--nocapture"])
            .env_clear()
            .env("TA_ROOTED", "1")
            .env("MINICODE_TEST", "1")
            .env("MINICODE_TEST_ROOT", root.path())
            .env("HOME", home)
            .output()
            .expect("rooted child");
        assert!(
            result.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }
}
