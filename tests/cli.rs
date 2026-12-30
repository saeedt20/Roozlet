use serde_json::Value;
use std::process::{Command, Output};

fn headless(args: &[&str], data: &std::path::Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rooz"))
        .args(args)
        .current_dir(data)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env("XDG_DATA_HOME", data)
        .output()
        .unwrap()
}

#[test]
fn headless_commands_resolve_data_from_an_unrelated_working_directory() {
    let temp = tempfile::tempdir().unwrap();
    let version = headless(&["--version"], temp.path());
    assert!(version.status.success());
    assert_eq!(
        String::from_utf8(version.stdout).unwrap().trim(),
        concat!("Roozlet ", env!("CARGO_PKG_VERSION"))
    );

    let status = headless(&["--check-data"], temp.path());
    assert!(status.status.success());
    let report: Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(report["datasets"][0]["days"], 365);
    assert_eq!(report["issues"].as_array().unwrap().len(), 0);
}

#[test]
fn cli_rejects_conflicting_flags_and_reports_invalid_user_data() {
    let temp = tempfile::tempdir().unwrap();
    let output = headless(&["--widget", "--calendar"], temp.path());
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("Usage"));
    // Windows always has a display, so there the card would open.
    #[cfg(unix)]
    {
        let output = headless(&["--widget"], temp.path());
        assert_eq!(output.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&output.stderr).contains("graphical display"));
    }

    let calendars = temp.path().join("rooz/calendars");
    std::fs::create_dir_all(&calendars).unwrap();
    std::fs::write(calendars.join("invalid.json"), "{}").unwrap();
    let output = headless(&["--check-data"], temp.path());
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["datasets"][0]["days"], 365);
    assert_eq!(report["issues"].as_array().unwrap().len(), 1);
}
