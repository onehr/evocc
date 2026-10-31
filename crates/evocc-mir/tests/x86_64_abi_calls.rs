use std::path::Path;
use std::process::Command;

#[test]
fn integer_calls_agree_with_gcc_and_clang_in_both_directions() {
    let driver = evocc_mir::Driver::locate().unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let directory = std::env::temp_dir().join(format!("evocc-x86-abi-{}", std::process::id()));
    assert!(!directory.exists());
    let generated = Command::new("python3")
        .arg(root.join("tools/x86_64/abi_shapes.py"))
        .arg(&directory)
        .output()
        .unwrap();
    assert!(generated.status.success(), "{generated:?}");
    let compiled = Command::new(driver.binary())
        .args(["--target=x86_64-unknown-linux-gnu", "--emit=asm"])
        .arg(directory.join("subject.c"))
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    std::fs::write(directory.join("subject.s"), compiled.stdout).unwrap();
    let output = Command::new("/usr/local/bin/container").args(["run", "--rm", "--platform", "linux/amd64", "--network", "none", "--cpus", "2", "--memory", "2G", "-v"])
        .arg(format!("{}:/work", directory.display())).args(["-w", "/work", "evo-nexlab-amd64:sealed", "sh", "-ec",
            "gcc-14 -c subject.s -o subject.o; failed=0; for cc in gcc-14 clang-19; do for opt in O0 O2; do $cc -$opt -c reference.c -o reference.o; $cc -$opt -c driver.c -o driver.o; $cc driver.o reference.o subject.o -o probe; $cc -$opt -S driver.c -o $cc-$opt-driver.s; printf '%s %s ' $cc $opt; ./probe || failed=1; done; done; exit $failed"])
        .output().unwrap();
    println!("{}", String::from_utf8_lossy(&output.stdout));
    assert!(
        output.status.success(),
        "{}\n{}\nretained {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
        directory.display()
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout)
            .matches("failed=0")
            .count(),
        4
    );
    std::fs::remove_dir_all(directory).unwrap();
}
