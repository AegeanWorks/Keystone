//! End-to-end CLI dogfooding with closed stdin and an ephemeral output jail.

use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "keystone_dogfood_{}_{}_{}", std::process::id(), label, line!()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(arguments: &[String]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_keystone"))
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .expect("keystone CLI must start")
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn golden_path_writes_a_frame_and_hostile_input_is_actionable() {
    let jail = TempDir::new("golden");
    let describe = run(&["--describe".to_string()]);
    assert!(describe.status.success());
    assert!(text(&describe).contains("engine: rust"));

    let frame = jail.0.join("frame.png");
    let rendered = run(&[
        "--headless".to_string(),
        "--size".to_string(), "32x32".to_string(),
        "--frames".to_string(), "1".to_string(),
        "--out".to_string(), frame.to_string_lossy().into_owned(),
    ]);
    assert!(rendered.status.success(), "{}", String::from_utf8_lossy(&rendered.stderr));
    assert!(text(&rendered).contains("rendered 32x32"));
    let png = std::fs::read(&frame).unwrap();
    assert_eq!(&png[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);

    let hostile = run(&["bogus".to_string()]);
    assert_eq!(hostile.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&hostile.stderr);
    assert!(stderr.contains("Why:"), "{stderr}");
    assert!(stderr.contains("Fix:"), "{stderr}");
    assert!(!stderr.contains("panicked at"), "{stderr}");
}

#[test]
fn simulation_trace_is_identical_across_fresh_processes() {
    let arguments = ["--simulate".to_string(), "120".to_string(), "--seed".to_string(), "7".to_string()];
    let first = run(&arguments);
    let second = run(&arguments);
    assert!(first.status.success());
    assert!(second.status.success());
    assert_eq!(text(&first), text(&second));
    assert!(text(&first).contains(
        "trace_sha256=7cf39e2554556841cfa4e2ebb2fcd17682bf3224bb6b929d1f3496c4e9aaaba4"
    ));
}
