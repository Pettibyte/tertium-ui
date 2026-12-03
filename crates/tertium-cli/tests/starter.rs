//! CLI smoke tests use a generated app outside the Tertium checkout.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn cli(cwd: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tertium"))
        .args(args)
        .current_dir(cwd)
        .output()
        .unwrap()
}

#[test]
fn starter_checks_and_rejects_a_bad_binding() {
    let parent =
        Scratch(std::env::temp_dir().join(format!("tertium-cli-test-{}", std::process::id())));
    fs::create_dir(&parent.0).unwrap();
    let output = cli(&parent.0, &["new", "example"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!cli(&parent.0, &["new", "example"]).status.success());
    let app = parent.0.join("example");
    let output = cli(&app, &["check"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(app.join(".tertium/routes.json").is_file());
    let path = app.join("app/index.t.json");
    let screen = fs::read_to_string(&path).unwrap();
    fs::write(path, screen.replace("/reference", "/missing")).unwrap();
    let output = cli(&app, &["check"]);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("index.t.json") && error.contains("/missing"),
        "{error}"
    );
}
