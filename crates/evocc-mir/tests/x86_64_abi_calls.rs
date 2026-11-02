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

/// The shapes of `tools/x86_64/abi_shapes.py`, with `options` for the generator:
/// EvoCC compiles one unit, and GCC 14 and Clang 19 compile the reference and
/// the driver at -O0 and -O2. The driver prints `checks=N failed=0`.
fn generated_calls_agree(label: &str, options: &[&str], checks: usize) {
    let driver = evocc_mir::Driver::locate().unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let directory =
        std::env::temp_dir().join(format!("evocc-x86-abi-{label}-{}", std::process::id()));
    assert!(!directory.exists());
    let generated = Command::new("python3")
        .arg(root.join("tools/x86_64/abi_shapes.py"))
        .arg(&directory)
        .args(options)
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
            .matches(&format!("checks={checks} failed=0"))
            .count(),
        4
    );
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn integer_calls_agree_with_gcc_and_clang_in_both_directions() {
    generated_calls_agree("integer", &[], 162);
}

/// Design Section 5.5: `float` and `double`, records of every SSE and mixed
/// class (one float, two floats in an eightbyte, a float triple, two doubles,
/// `{double, long}` and `{long, double}`, unions, arrays, a bit-field beside a
/// float, an empty record, a record aligned to 16, MEMORY records), exhaustion
/// of the eight SSE registers by 7, 8 and 9 operands, six general registers
/// with a double behind, ten records of both classes in one call, and
/// results in `%xmm0`, `%xmm1`, `%rax` and `%rdx`.
#[test]
fn sse_and_mixed_calls_agree_with_gcc_and_clang_in_both_directions() {
    generated_calls_agree("sse", &["--sse"], 251);
}

/// Design Section 5.5 for the x87 and complex classes: a `long double` and the
/// three `_Complex` types as scalars, as results and in records (X87 and X87UP
/// alone, in a union, nested, with an empty member, packed, with an integer, in
/// memory, aligned to 32), and the records of the three classes in one call.
/// Clang 19 agrees with GCC 14 on all of them.
#[test]
fn x87_and_complex_calls_agree_with_gcc_and_clang_in_both_directions() {
    generated_calls_agree("x87", &["--sse", "--x87"], 311);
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

/// The floating-point, mixed and variadic programs of `tests/riscv64/abi` have
/// no target in them. EvoCC compiles each callee, which also calls back into
/// its driver, and GCC 14 and Clang 19 build the driver at -O0 and -O2. The
/// variadic program covers a callee for every count of named registers, a
/// `va_list` handed to another function, `va_copy` and an `__int128` after a
/// register that stays free.
///
/// Clang 19 disagrees with itself on that last case: `aligned` fails when
/// Clang builds both the caller and the callee. GCC 14 decides, and EvoCC
/// agrees with GCC 14 in both directions.
#[test]
fn shared_floating_and_variadic_programs_agree_with_gcc_in_both_directions() {
    let driver = evocc_mir::Driver::locate().unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let directory =
        std::env::temp_dir().join(format!("evocc-x86-shared-float-{}", std::process::id()));
    assert!(!directory.exists());
    std::fs::create_dir(&directory).unwrap();
    for entry in std::fs::read_dir(root.join("tests/riscv64/abi")).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), directory.join(entry.file_name())).unwrap();
    }
    let shapes = ["floats", "mixed", "varargs"];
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
        "for shape in {}; do for cc in gcc-14 clang-19; do for opt in O0 O2; do\n\
         $cc -$opt -o prog ${{shape}}_driver.c ${{shape}}_callee.s 2>err.txt || {{ echo \"BUILD $shape $cc $opt\"; head -c 300 err.txt; continue; }}\n\
         ./prog > out.txt; status=$?\n\
         echo \"== $shape $cc $opt status=$status lines=$(wc -l < out.txt)\"; grep -v ' ok$' out.txt\n\
         done; done; done\nexit 0\n",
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
        "{stdout}\nretained {}",
        directory.display()
    );
    let sections: Vec<&str> = stdout.split("== ").skip(1).collect();
    assert_eq!(sections.len(), 12, "{stdout}");
    for section in sections {
        let (heading, failures) = section.split_once('\n').unwrap_or((section, ""));
        let known = heading.starts_with("varargs clang-19");
        let expected: Vec<&str> = if known {
            vec![
                "varargs.gcc-to-gcc.aligned FAIL 0x30",
                "varargs.gcc-to-evocc.aligned FAIL 0x30",
            ]
        } else {
            vec![]
        };
        assert_eq!(
            failures.lines().collect::<Vec<_>>(),
            expected,
            "{heading}: {stdout}"
        );
        assert!(
            heading.contains(&format!("status={}", i32::from(known))),
            "{heading}"
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}
