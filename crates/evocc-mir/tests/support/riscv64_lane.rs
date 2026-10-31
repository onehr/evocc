//! Run cases of `tools/riscv64/lane.py` from a test. The lane runs RISC-V64
//! programs under QEMU in the pinned image; nothing RISC-V runs on the host.
//! Each test writes its inputs and its manifest below
//! `target/riscv64-tests/<name>` and gives the lane its own work directory.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

pub const IMAGE: &str = "evo-riscv64-probe:20261028";

/// The repository root, which holds every lane input.
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root")
}

/// Why the lane cannot run on this host, or `None` when it can.
pub fn unavailable() -> Option<String> {
    let listing = Command::new("/usr/local/bin/container")
        .args(["image", "list"])
        .output();
    let Ok(listing) = listing.map_err(|error| error.to_string()) else {
        return Some("the container runtime is absent".to_owned());
    };
    let (name, tag) = IMAGE.split_once(':').expect("a tagged image");
    let present = listing.status.success()
        && String::from_utf8_lossy(&listing.stdout)
            .lines()
            .any(|line| {
                let mut columns = line.split_whitespace();
                columns.next() == Some(name) && columns.next() == Some(tag)
            });
    (!present).then(|| format!("{IMAGE} is absent"))
}

/// A JSON string literal.
pub fn json(text: &str) -> String {
    let mut quoted = String::from('"');
    for character in text.chars() {
        match character {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

/// One unit of a case: a path below the case directory and the assembler of
/// a `.s` unit.
pub fn unit(path: &str, assembler: &str, audit: bool) -> String {
    format!(
        "{{\"path\": {}, \"assembler\": {}, \"audit\": {audit}}}",
        json(path),
        json(assembler)
    )
}

/// A unit that goes into `libcase.so` when its case is in mode `shared`.
pub fn shared_unit(path: &str, assembler: &str) -> String {
    format!(
        "{{\"path\": {}, \"assembler\": {}, \"audit\": true, \"shared\": true}}",
        json(path),
        json(assembler)
    )
}

/// A case linked and run in `mode`: `static`, `pie` or `shared`.
pub fn case_in_mode(
    name: &str,
    mode: &str,
    (units, headers): (&[String], &[String]),
    (link_flags, expect, timeout): (&[&str], &str, u32),
) -> String {
    let headers: Vec<String> = headers.iter().map(|header| json(header)).collect();
    let flags: Vec<String> = link_flags.iter().map(|flag| json(flag)).collect();
    format!(
        "{{\"name\": {}, \"units\": [{}], \"headers\": [{}], \"mode\": {}, \"link_flags\": [{}], \"timeout\": {timeout}, \"expect\": {expect}}}",
        json(name),
        units.join(", "),
        headers.join(", "),
        json(mode),
        flags.join(", ")
    )
}

/// One case: its name, units, headers, `expect` object and run timeout in
/// seconds.
pub fn case(
    name: &str,
    units: &[String],
    headers: &[String],
    expect: &str,
    timeout: u32,
) -> String {
    let headers: Vec<String> = headers.iter().map(|header| json(header)).collect();
    format!(
        "{{\"name\": {}, \"units\": [{}], \"headers\": [{}], \"timeout\": {timeout}, \"expect\": {expect}}}",
        json(name),
        units.join(", "),
        headers.join(", ")
    )
}

pub struct Lane {
    pub dir: PathBuf,
    name: String,
}

impl Lane {
    /// An empty input directory for the test `name`.
    pub fn new(name: &str) -> Self {
        let dir = root().join("target/riscv64-tests").join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a lane input directory");
        Self {
            dir,
            name: name.to_owned(),
        }
    }

    /// Write one input and return its path relative to the manifest.
    pub fn write(&self, file: &str, contents: &str) -> String {
        std::fs::write(self.dir.join(file), contents).expect("a lane input");
        file.to_owned()
    }

    /// A path of the repository, relative to the manifest.
    pub fn repository(&self, path: &str) -> String {
        format!("../../../{path}")
    }

    /// Run the cases. `Ok` holds the per-case JSON lines when every case
    /// passes; `Err` holds the lane's whole output otherwise.
    pub fn run(&self, cases: &[String]) -> Result<String, String> {
        let manifest = format!(
            "{{\"schema\": \"evocc-riscv64-lane-v1\", \"cases\": [\n{}\n]}}\n",
            cases.join(",\n")
        );
        let path = self.dir.join("manifest.json");
        std::fs::write(&path, manifest).expect("a lane manifest");
        let output = Command::new("python3")
            .current_dir(root())
            .arg("tools/riscv64/lane.py")
            .arg("run")
            .arg(&path)
            .arg("--work")
            .arg(format!("target/riscv64-lane/test-{}", self.name))
            .output()
            .expect("python3 runs the lane");
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        if output.status.success() {
            Ok(stdout)
        } else {
            Err(format!(
                "{stdout}\n{}",
                String::from_utf8_lossy(&output.stderr)
            ))
        }
    }
}

/// The first `limit` bytes of a long report.
pub fn excerpt(text: &str, limit: usize) -> &str {
    let mut end = text.len().min(limit);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// A case with arguments for the link step, such as `-static-pie`.
pub fn case_linked(
    name: &str,
    (units, headers): (&[String], &[String]),
    link_flags: &[&str],
    expect: &str,
) -> String {
    case_timed(name, (units, headers), link_flags, (expect, 20))
}

/// A linked case with its own run timeout in seconds.
pub fn case_timed(
    name: &str,
    (units, headers): (&[String], &[String]),
    link_flags: &[&str],
    (expect, timeout): (&str, u32),
) -> String {
    let headers: Vec<String> = headers.iter().map(|header| json(header)).collect();
    let flags: Vec<String> = link_flags.iter().map(|flag| json(flag)).collect();
    format!(
        "{{\"name\": {}, \"units\": [{}], \"headers\": [{}], \"link_flags\": [{}], \"timeout\": {timeout}, \"expect\": {expect}}}",
        json(name),
        units.join(", "),
        headers.join(", "),
        flags.join(", ")
    )
}
