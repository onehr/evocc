//! T06: a commit moves a file that `build.rs` watches, in the main worktree and
//! in a linked one, so `evocc --version` names the new commit without a clean
//! build. Cargo runs the script again when a watched file changes.

#[allow(dead_code)]
#[path = "../build.rs"]
mod build_script;

use std::path::{Path, PathBuf};
use std::process::Command;

fn git(directory: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(directory)
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(arguments)
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// An empty directory that the test removes when it ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "evocc-build-revision-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The path and bytes of each file that the script watches in `root`.
fn watched(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    build_script::watched(root)
        .into_iter()
        .map(|path| {
            let bytes = std::fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect()
}

/// A repository with one commit on `trunk`.
fn repository(scratch: &Scratch) -> PathBuf {
    let main = scratch.0.join("main");
    std::fs::create_dir_all(&main).unwrap();
    git(&main, &["init", "-q", "-b", "trunk"]);
    git(&main, &["commit", "-q", "--allow-empty", "-m", "first"]);
    main
}

fn commit_moves_a_watched_file(root: &Path) {
    let before = watched(root);
    let first = git(root, &["rev-parse", "HEAD"]);
    git(root, &["commit", "-q", "--allow-empty", "-m", "second"]);
    assert_ne!(git(root, &["rev-parse", "HEAD"]), first);
    let after = watched(root);
    assert_ne!(
        before, after,
        "no watched file changed with the commit; watched: {after:?}"
    );
}

#[test]
fn a_commit_in_the_main_worktree_moves_a_watched_file() {
    let scratch = Scratch::new("main");
    commit_moves_a_watched_file(&repository(&scratch));
}

#[test]
fn a_commit_on_a_branch_of_a_linked_worktree_moves_a_watched_file() {
    let scratch = Scratch::new("branch");
    let main = repository(&scratch);
    let linked = scratch.0.join("linked");
    git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feature",
            linked.to_str().unwrap(),
        ],
    );
    // The branch lives in the directory that the worktrees share.
    assert!(
        watched(&linked)
            .iter()
            .any(|(path, _)| path.ends_with("refs/heads/feature")),
        "the branch of the linked worktree is not watched: {:?}",
        watched(&linked)
    );
    commit_moves_a_watched_file(&linked);
}

#[test]
fn a_commit_on_a_detached_head_of_a_linked_worktree_moves_a_watched_file() {
    let scratch = Scratch::new("detached");
    let main = repository(&scratch);
    let linked = scratch.0.join("linked");
    git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            linked.to_str().unwrap(),
        ],
    );
    commit_moves_a_watched_file(&linked);
}
