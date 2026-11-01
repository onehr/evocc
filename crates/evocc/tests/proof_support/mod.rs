//! Helpers of the proof-required tests: the commands, the failure contract and
//! the assertions on the record of an accepted compilation.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

pub const REJECTED: i32 = 3;
pub const INPUT: i32 = 4;
pub const CHECKER: i32 = 5;
pub const UNSUPPORTED: i32 = 6;

pub fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn fixture(name: &str) -> PathBuf {
    repository().join("tests/fixtures/verification").join(name)
}

pub fn test_checker(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/proof-required")
        .join(name)
}

pub fn lean_checker() -> PathBuf {
    let checker = std::env::var_os("EVOCC_PROOF_CHECKER")
        .map(PathBuf::from)
        .unwrap_or_else(|| repository().join("lean/.lake/build/bin/evoir-sem"));
    assert!(
        checker.is_file(),
        "the compiled Lean checker {} is missing; run `lake build evoir-sem` in lean/",
        checker.display()
    );
    checker
}

/// A new path for a proof directory. The driver creates the directory. The
/// test removes it at the end.
pub struct Scratch(PathBuf);

impl std::ops::Deref for Scratch {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn new_directory() -> Scratch {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!(
        "evocc-proof-required-{}-{}",
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&path);
    Scratch(path)
}

pub fn source_file(text: &str) -> PathBuf {
    let path = new_directory().with_extension("c");
    std::fs::write(&path, text).unwrap();
    path
}

pub fn evocc(arguments: &[&str], source: &Path, environment: &[(&str, &Path)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_evocc"));
    command
        .args(arguments)
        .arg(source)
        .env_remove("EVOCC_PROOF_CHECKER");
    for (key, value) in environment {
        command.env(key, value);
    }
    command.output().unwrap()
}

/// Proof-required arguments with one or more entries.
pub fn proof_arguments(directory: &Path, checker: &Path, extra: &[&str]) -> Vec<String> {
    let mut arguments = vec![
        "--emit=asm".to_owned(),
        format!("--proof-required={}", directory.display()),
        format!("--proof-checker={}", checker.display()),
        "-O0".to_owned(),
        "-fno-builtin".to_owned(),
    ];
    arguments.extend(extra.iter().map(|argument| (*argument).to_owned()));
    arguments
}

pub fn run_proof(
    directory: &Path,
    checker: &Path,
    extra: &[&str],
    source: &Path,
    environment: &[(&str, &Path)],
) -> Output {
    let arguments = proof_arguments(directory, checker, extra);
    let arguments = arguments.iter().map(String::as_str).collect::<Vec<_>>();
    evocc(&arguments, source, environment)
}

/// The failure contract: the exit code, no standard output, no output file and
/// no record.
pub fn assert_refused(output: &Output, directory: &Path, code: i32, reason: &str) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(code), "{stderr}");
    assert!(output.stdout.is_empty(), "standard output must be empty");
    assert!(
        !directory.join("output.s").exists(),
        "output.s must not exist"
    );
    assert!(
        !directory.join("record.json").exists(),
        "record.json must not exist"
    );
    assert!(stderr.contains("no output was written"), "{stderr}");
    assert!(stderr.contains(reason), "expected `{reason}` in: {stderr}");
}

/// The stage identifiers of the record, in pipeline order. They are the
/// stage arguments of `evoir-sem --check-stage`, and `pipeline` is the row of
/// `evoir-sem --check-pipeline`.
pub const STAGES: [&str; 5] = [
    "source-to-evoir",
    "rewrite",
    "lowering",
    "allocation",
    "frame-emission",
];

/// The text of one stage row of the record, up to the next stage row.
pub fn row<'a>(record: &'a str, stage: &str) -> &'a str {
    let at = record.find(&format!("\"id\": \"{stage}\",")).unwrap();
    let end = record[at + 1..]
        .find("\"id\": \"")
        .map_or(record.len(), |next| at + 1 + next);
    &record[at..end]
}

pub fn digest(path: &Path) -> String {
    evocc_proof::sha256_hex(&std::fs::read(path).unwrap())
}

pub const SCOPE: &str = "checked from typed Core source to final assembly text";

/// The record assertions of every accepted compilation. `checked` lists the
/// stages with the status CHECKED. The other stages are NOT_CHECKED.
pub fn assert_record(record: &str, checked: &[&str]) {
    assert!(record.contains("\"result\": \"CHECKED_TO_FINAL_ASSEMBLY\""));
    assert!(record.contains(&format!("\"scope\": \"{SCOPE}\"")));
    assert!(record.contains("\"all_stages_checked\": true"));
    assert!(record.contains("\"checked\": true"));
    let compiler = record.split_once("\"compiler\": {").unwrap().1;
    let compiler = compiler.split_once("\"sha256\": \"").unwrap().1;
    let compiler = compiler.split_once('"').unwrap().0;
    assert_eq!(compiler.len(), 64, "compiler digest: {compiler}");
    assert!(compiler.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert!(!record.to_lowercase().contains("verified"), "{record}");
    for trusted in [
        "the Lean kernel",
        "the readers of the input files",
        "the printer of the assembly AST",
        "the AArch64 subset",
        "AbiSourceEntry",
        "only the low w bits of its register or 8-byte stack slot",
        "the assembler, the linker",
    ] {
        assert!(
            record.contains(trusted),
            "the trusted list must name {trusted}"
        );
    }
    assert!(
        !record.contains("zero-extended argument values"),
        "the trusted list must not name the removed argument limit"
    );
    let order = STAGES
        .iter()
        .chain(&["pipeline"])
        .map(|stage| record.find(&format!("\"id\": \"{stage}\",")).unwrap())
        .collect::<Vec<_>>();
    assert!(order.is_sorted(), "stage order {order:?}");
    // The record has one identifier per row and no separate name.
    assert_eq!(record.matches("\"id\": ").count(), STAGES.len() + 1);
    assert!(!record.contains("\"name\": "), "{record}");
    for stage in STAGES {
        let status = if checked.contains(&stage) {
            "CHECKED"
        } else {
            "NOT_CHECKED"
        };
        let expected = format!("\"status\": \"{status}\"");
        assert!(row(record, stage).contains(&expected), "{stage}: {status}");
    }
    let allocation = row(record, "allocation");
    assert!(allocation.contains("\"path\": \"inputs/post-ssa-evomir.json\""));
    assert!(allocation.contains("\"path\": \"inputs/allocation.json\""));
    assert!(allocation.contains("STAGE_ACCEPTED stage=allocation entry="));
    assert!(allocation.contains("scope=post-ssa-mir-to-allocated-mir"));
    for path in [
        "inputs/allocation.json",
        "inputs/asm-ast.json",
        "inputs/assembly.s",
    ] {
        assert!(row(record, "frame-emission").contains(&format!("\"path\": \"{path}\"")));
    }
    assert!(row(record, "frame-emission").contains("scope=allocated-mir-to-assembly-text"));
    // The final decision: one pipeline check for each entry, after the stage
    // rows.
    let pipeline = &record[record.find("\"id\": \"pipeline\",").unwrap()..];
    assert!(pipeline.contains("\"status\": \"CHECKED\""));
    assert!(pipeline.contains("EvoIR.Pipeline.checkPipelineTexts_sound"));
    assert!(pipeline.contains("PIPELINE_ACCEPTED entry="));
    assert!(pipeline.contains("scope=source-to-assembly-text"));
    assert!(record.contains(
        "\"note\": \"frame-emission checked these bytes: the printed assembly AST is equal to them.\""
    ));
}

/// The digest chain of the record: each pair of files names one link, in
/// stage order. Both files of a pair must have the same digest. `links` are
/// the links before the post-SSA file. The chain then has three fixed links:
/// the post-SSA file of `lowering` and `allocation`, the allocation export of
/// `allocation` and `frame-emission`, and the text that `frame-emission`
/// checked and the published `output.s`.
pub fn assert_chain(directory: &Path, record: &str, links: &[(&str, &str)]) {
    let mut pairs = links
        .iter()
        .map(|(left, right)| (format!("inputs/{left}"), format!("inputs/{right}")))
        .collect::<Vec<_>>();
    for file in ["post-ssa-evomir.json", "allocation.json"] {
        pairs.push((format!("inputs/{file}"), format!("inputs/{file}")));
    }
    pairs.push(("inputs/assembly.s".into(), "output.s".into()));
    let chain = &record[record.find("\"chain\"").unwrap()..];
    let mut at = 0;
    for (left, right) in &pairs {
        let link = digest(&directory.join(left));
        assert_eq!(link, digest(&directory.join(right)), "{left} and {right}");
        at += chain[at..]
            .find(&link)
            .expect("the chain names each link in order")
            + 1;
    }
    assert!(chain[at..].contains("\"stage\": \"publication\""));
    // Each reader of a link is named by its stage identifier.
    for stage in [
        "source-to-evoir",
        "lowering",
        "allocation",
        "frame-emission",
    ] {
        let reader = format!("\"stage\": \"{stage}\"");
        assert!(chain.contains(&reader), "chain reader {stage}");
    }
    assert_eq!(chain.matches("\"read_by\"").count(), pairs.len());
}
