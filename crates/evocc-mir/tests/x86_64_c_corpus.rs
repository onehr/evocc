//! The C corpora on x86-64 (design Sections 5.3 and 6, M2). EvoCC builds each
//! program for `x86_64-unknown-linux-gnu`, GCC 14 builds the same source at
//! -O0, and both run in the amd64 image. The exit statuses must agree.
//!
//! The Day 7 memory corpus (128 programs) runs with the workspace tests. The
//! Day 5 scalar corpus (256 programs) is the ignored lane, as on AArch64.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use evocc_mir::Driver;

const CONTAINER_BIN: &str = "/usr/local/bin/container";
const IMAGE: &str = "evo-nexlab-amd64:sealed";

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the crate lives two directories below the workspace root")
        .to_path_buf()
}

/// Why the amd64 image cannot run here, or `None`.
fn unavailable() -> Option<String> {
    if !Path::new(CONTAINER_BIN).exists() {
        return Some(format!("{CONTAINER_BIN} is absent"));
    }
    let listed = Command::new(CONTAINER_BIN)
        .args(["image", "list"])
        .output()
        .ok()
        .filter(|listed| listed.status.success());
    let Some(listed) = listed else {
        return Some("the container runtime is not started".to_owned());
    };
    let (name, tag) = IMAGE.split_once(':').expect("a tagged image");
    let present = String::from_utf8_lossy(&listed.stdout).lines().any(|line| {
        let mut columns = line.split_whitespace();
        columns.next() == Some(name) && columns.next() == Some(tag)
    });
    (!present).then(|| format!("{IMAGE} is absent"))
}

/// The Day 7 memory programs that have a defined result.
fn day7(directory: &Path) -> Vec<PathBuf> {
    let output = Command::new("python3")
        .arg(workspace().join("tests/acceptance/day7-memory-corpus.py"))
        .arg("materialize-defined")
        .arg(directory)
        .output()
        .expect("python3");
    assert!(output.status.success(), "{output:?}");
    let mut sources: Vec<PathBuf> = std::fs::read_dir(directory)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|suffix| suffix == "c"))
        .collect();
    sources.sort();
    sources
}

/// The string value of `key` in one JSON line of the Day 5 emitter.
fn json_field(line: &str, key: &str) -> Option<String> {
    let marker = format!("\"{key}\": \"");
    let rest = &line[line.find(&marker)? + marker.len()..];
    let mut text = String::new();
    let mut escaped = false;
    let mut characters = rest.chars();
    while let Some(character) = characters.next() {
        if escaped {
            text.push(match character {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                'u' => {
                    let code: String = characters.by_ref().take(4).collect();
                    char::from_u32(u32::from_str_radix(&code, 16).ok()?)?
                }
                other => other,
            });
            escaped = false;
        } else if character == '\\' {
            escaped = true;
        } else if character == '"' {
            return Some(text);
        } else {
            text.push(character);
        }
    }
    None
}

/// The Day 5 scalar programs that have a defined result.
fn day5(directory: &Path) -> Vec<PathBuf> {
    std::fs::create_dir_all(directory).unwrap();
    let output = Command::new("python3")
        .arg(workspace().join("tests/acceptance/day5-scalar-interpreter.py"))
        .arg("emit-jsonl")
        .output()
        .expect("python3");
    assert!(output.status.success(), "{output:?}");
    let mut sources = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let (Some(id), Some(body)) = (json_field(line, "id"), json_field(line, "source")) else {
            continue;
        };
        if id.starts_with("defined.") {
            let path = directory.join(format!("{id}.c"));
            std::fs::write(&path, body).unwrap();
            sources.push(path);
        }
    }
    sources.sort();
    sources
}

/// One batch run in the image: both builds of every program, one line each.
const RUNNER: &str = r#"#!/bin/sh
cd /work || exit 2
for s in *.s; do
  base="${s%.s}"
  if ! gcc-14 -o "$base.mine" "$s" 2>"$base.link.err"; then
    echo "$base link $(head -c 200 "$base.link.err" | tr '\n' ' ')"
    continue
  fi
  ./"$base.mine" >/dev/null 2>&1
  mine=$?
  if ! gcc-14 -std=c11 -O0 -o "$base.theirs" "$base.c" 2>"$base.cc.err"; then
    echo "$base reference $(head -c 200 "$base.cc.err" | tr '\n' ' ')"
    continue
  fi
  ./"$base.theirs" >/dev/null 2>&1
  theirs=$?
  echo "$base run $mine $theirs"
done
"#;

/// The first `E` code in a diagnostic, so refusals rank by what stopped them.
fn first_code(text: &str) -> String {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .find(|word| {
            word.len() >= 5
                && word.starts_with('E')
                && word[1..].chars().all(|c| c.is_ascii_digit())
        })
        .unwrap_or("unnamed")
        .to_owned()
}

fn measure(corpus: &str, sources: &[PathBuf]) {
    if let Some(reason) = unavailable() {
        println!("skipped={reason}");
        return;
    }
    let driver = Driver::locate().expect("the evocc binary");
    let work =
        std::env::temp_dir().join(format!("evocc-x86-corpus-{corpus}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let mut refused: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut names = Vec::new();
    for source in sources {
        let name = source.file_stem().unwrap().to_string_lossy().into_owned();
        let compiled = Command::new(driver.binary())
            .args([
                "--target=x86_64-unknown-linux-gnu",
                "--emit=asm",
                "-nostdinc",
            ])
            .arg(source)
            .output()
            .unwrap();
        if !compiled.status.success() {
            refused
                .entry(first_code(&String::from_utf8_lossy(&compiled.stderr)))
                .or_default()
                .push(name);
            continue;
        }
        std::fs::write(work.join(format!("{name}.s")), compiled.stdout).unwrap();
        std::fs::copy(source, work.join(format!("{name}.c"))).unwrap();
        names.push(name);
    }
    let runner = work.join("runner.sh");
    std::fs::write(&runner, RUNNER).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&runner, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let output = Command::new(CONTAINER_BIN)
        .args([
            "run",
            "--rm",
            "--platform",
            "linux/amd64",
            "--network",
            "none",
            "--cpus",
            "2",
            "--memory",
            "2G",
        ])
        .arg("--volume")
        .arg(format!("{}:/work", work.display()))
        .args([IMAGE, "/work/runner.sh"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        output.status.success(),
        "the container run failed:\n{}\n{stdout}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut ran = 0_usize;
    let mut agreeing = 0_usize;
    let mut stopped = Vec::new();
    let mut disagreements = Vec::new();
    for line in stdout.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        match fields.as_slice() {
            [name, "run", mine, theirs] => {
                ran += 1;
                if mine == theirs {
                    agreeing += 1;
                } else {
                    disagreements.push(format!("{name}: GCC 14 said {theirs}, EvoCC said {mine}"));
                }
            }
            [name, kind, ..] if matches!(*kind, "link" | "reference") => {
                stopped.push(line.to_owned());
                let _ = name;
            }
            _ => {}
        }
    }
    println!("corpus={corpus}");
    println!("programs={}", sources.len());
    println!(
        "refused={}",
        refused
            .iter()
            .map(|(code, list)| format!("{code}:{}", list.len()))
            .collect::<Vec<_>>()
            .join(",")
    );
    println!("compiled={}", names.len());
    println!("ran={ran}");
    println!("agreeing={agreeing}");
    for line in disagreements.iter().chain(&stopped) {
        println!("{line}");
    }
    let _ = std::fs::remove_dir_all(&work);
    assert!(refused.is_empty(), "refused: {refused:?}");
    assert!(
        stopped.is_empty() && disagreements.is_empty(),
        "{stopped:?} {disagreements:?}"
    );
    assert_eq!(ran, sources.len());
    assert_eq!(agreeing, ran);
}

#[test]
fn the_day7_memory_corpus_agrees_with_gcc_14_at_o0() {
    let directory = std::env::temp_dir().join(format!("evocc-x86-day7-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    let sources = day7(&directory);
    assert_eq!(sources.len(), 128);
    measure("day7", &sources);
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
#[ignore = "standing campaign: the Day 5 scalar corpus through the amd64 image"]
fn the_day5_scalar_corpus_agrees_with_gcc_14_at_o0() {
    let directory = std::env::temp_dir().join(format!("evocc-x86-day5-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    let sources = day5(&directory);
    assert_eq!(sources.len(), 256);
    measure("day5", &sources);
    let _ = std::fs::remove_dir_all(directory);
}
