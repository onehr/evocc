//! The usage text of `evocc` names every value that `--target` accepts (M6c).

use std::process::Command;

const TARGETS: [&str; 4] = [
    "aarch64-apple-darwin",
    "aarch64-unknown-linux-gnu",
    "riscv64-unknown-linux-gnu",
    "x86_64-unknown-linux-gnu",
];

fn usage() -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_evocc"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(output.status.success());
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    text
}

/// The names after `--target=`, with the continuation line of the list.
fn listed(text: &str) -> Vec<String> {
    let mut lines = text
        .lines()
        .skip_while(|line| !line.trim_start().starts_with("--target="));
    let mut names = String::new();
    let first = lines.next().expect("a --target line");
    names.push_str(first.trim_start().trim_start_matches("--target="));
    while names.ends_with('|') {
        names.push_str(lines.next().expect("a continuation line").trim());
    }
    names.split('|').map(str::to_owned).collect()
}

#[test]
fn the_usage_text_lists_each_target() {
    let names = listed(&usage());
    assert_eq!(names, TARGETS);
}

#[test]
fn the_driver_accepts_each_listed_target() {
    for name in listed(&usage()) {
        let output = Command::new(env!("CARGO_BIN_EXE_evocc"))
            .args([
                "--target",
                &name,
                "-fsyntax-only",
                "-x",
                "c",
                "-w",
                "/dev/null",
            ])
            .env_remove("EVOCC_SYSROOT")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
