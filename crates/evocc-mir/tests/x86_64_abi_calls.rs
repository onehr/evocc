use std::path::Path;
use std::process::Command;

/// The LLVM assembler on the host accepts the text that GNU as accepts.
fn llvm_accepts(assembly: &Path) {
    let output = Command::new("clang")
        .args(["-target", "x86_64-unknown-linux-gnu", "-c"])
        .arg(assembly)
        .arg("-o")
        .arg(assembly.with_extension("llvm.o"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}: {}",
        assembly.display(),
        String::from_utf8_lossy(&output.stderr)
    );
}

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
    llvm_accepts(&directory.join("subject.s"));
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

/// The integer programs of `tests/riscv64/abi` have no target in them: records
/// of every size and class, `__int128`, stack arguments and callee-saved
/// registers. EvoCC compiles each callee, which also calls back into its
/// driver, and GCC 14 and Clang 19 build the driver at -O0 and -O2.
#[test]
fn shared_integer_programs_agree_with_gcc_and_clang_in_both_directions() {
    let driver = evocc_mir::Driver::locate().unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let directory =
        std::env::temp_dir().join(format!("evocc-x86-shared-abi-{}", std::process::id()));
    assert!(!directory.exists());
    std::fs::create_dir(&directory).unwrap();
    for entry in std::fs::read_dir(root.join("tests/riscv64/abi")).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), directory.join(entry.file_name())).unwrap();
    }
    let shapes = ["args", "wide", "saved", "records"];
    for shape in shapes {
        let compiled = Command::new(driver.binary())
            .args([
                "--target=x86_64-unknown-linux-gnu",
                "--emit=asm",
                "-nostdinc",
            ])
            .arg(directory.join(format!("{shape}_callee.c")))
            .output()
            .unwrap();
        assert!(
            compiled.status.success(),
            "{shape}: {}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        std::fs::write(directory.join(format!("{shape}_callee.s")), compiled.stdout).unwrap();
        llvm_accepts(&directory.join(format!("{shape}_callee.s")));
    }
    let script = format!(
        "fail=0\nfor shape in {}; do for cc in gcc-14 clang-19; do for opt in O0 O2; do\n\
         $cc -$opt -o prog ${{shape}}_driver.c ${{shape}}_callee.s 2>err.txt || {{ echo \"BUILD $shape $cc $opt\"; head -c 300 err.txt; fail=1; continue; }}\n\
         ./prog > out.txt; status=$?\n\
         if [ $status -ne 0 ] || ! cmp -s out.txt $shape.expected; then echo \"FAIL $shape $cc $opt status=$status\"; diff out.txt $shape.expected | head -5; fail=1; else echo \"ok $shape $cc $opt\"; fi\n\
         done; done; done\nexit $fail\n",
        shapes.join(" ")
    );
    std::fs::write(directory.join("run.sh"), script).unwrap();
    let output = Command::new("/usr/local/bin/container")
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
            "-v",
        ])
        .arg(format!("{}:/work", directory.display()))
        .args(["-w", "/work", "evo-nexlab-amd64:sealed", "sh", "run.sh"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    println!("{stdout}");
    assert!(
        output.status.success(),
        "{stdout}\n{}\nretained {}",
        String::from_utf8_lossy(&output.stderr),
        directory.display()
    );
    assert_eq!(
        stdout.matches("\nok ").count() + usize::from(stdout.starts_with("ok ")),
        16
    );
    std::fs::remove_dir_all(directory).unwrap();
}
