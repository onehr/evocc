use std::io::Write;
use std::process::{Command, Output, Stdio};

const TARGET: &str = "--target=x86_64-unknown-linux-gnu";

fn run(args: &[&str], source: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_evocc"))
        .args(args)
        .env_remove("EVOCC_SYSROOT")
        .env_remove("EVOCC_BENCH_SYSROOT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(source.as_bytes());
    child.wait_with_output().unwrap()
}

#[test]
fn target_queries_and_source_checkout_headers_select_x86_64() {
    let machine = run(&[TARGET, "-dumpmachine"], "");
    assert!(machine.status.success(), "{:?}", machine);
    assert_eq!(machine.stdout, b"x86_64-unknown-linux-gnu\n");
    let resource = run(&[TARGET, "-print-file-name=include"], "");
    assert!(resource.status.success(), "{:?}", resource);
    let resource = String::from_utf8(resource.stdout).unwrap();
    assert!(
        resource.contains("sysroot/x86_64-unknown-linux-gnu/usr/lib/gcc/x86_64-linux-gnu/"),
        "{resource}"
    );
    let output = run(&[TARGET, "-fsyntax-only", "-x", "c", "/dev/stdin"],
        "#include <stddef.h>\n#include <stdint.h>\n#include <stdio.h>\n_Static_assert(sizeof(size_t)==8, \"size\");\nint main(void){return 0;}\n");
    assert!(output.status.success(), "{:?}", output);
}

#[test]
fn assembler_uses_the_selected_linux_machine() {
    let object = std::env::temp_dir().join(format!("evocc-x86-assembler-{}.o", std::process::id()));
    assert!(!object.exists());
    let output = run(
        &[
            TARGET,
            "-c",
            "-x",
            "assembler",
            "-",
            "-o",
            object.to_str().unwrap(),
        ],
        ".text\n.globl f\nf:\n movl $7, %eax\n ret\n.section .note.GNU-stack,\"\",@progbits\n",
    );
    assert!(output.status.success(), "{:?}", output);
    let bytes = std::fs::read(&object).unwrap();
    std::fs::remove_file(object).unwrap();
    assert_eq!(&bytes[..6], b"\x7fELF\x02\x01");
    assert_eq!(u16::from_le_bytes([bytes[18], bytes[19]]), 62);
}

#[test]
fn character_and_extended_storage_macros_match_the_source_layout() {
    let source = concat!(
        "#if !defined(__x86_64__) || defined(__aarch64__) || defined(__ARM_SIZEOF_WCHAR_T)\n#error target\n#endif\n",
        "#if __SIZEOF_LONG_DOUBLE__ != 16 || __LDBL_MANT_DIG__ != 64\n#error long_double\n#endif\n",
        "#if __WCHAR_MIN__ != (-2147483647 - 1) || __WCHAR_MAX__ != 2147483647\n#error wchar\n#endif\n",
        "#if defined(__SSE__) || defined(__SSE2__) || defined(__MMX__)\n#error vector_header_profile\n#endif\n",
        "_Static_assert((char)-1 < 0, \"signed_char\");\n",
        "_Static_assert((__WCHAR_TYPE__)-1 < 0, \"signed_wchar\");\n",
        "_Static_assert(sizeof(long double)==16, \"long_double\");\n",
        "int main(void){return 0;}\n",
    );
    let output = run(&["--check", TARGET, "/dev/stdin"], source);
    assert!(output.status.success(), "{:?}", output);
    let output = run(&["--check", "-funsigned-char", TARGET, "/dev/stdin"],
        "#ifndef __CHAR_UNSIGNED__\n#error char\n#endif\nint main(void){return (char)-1 == 255 ? 0 : 1;}\n");
    assert!(output.status.success(), "{:?}", output);
    assert!(String::from_utf8_lossy(&output.stdout).contains("main returned 0"));
    let output = run(&["--check", TARGET, "-fshort-wchar", "/dev/stdin"],
        "_Static_assert(sizeof(__WCHAR_TYPE__)==2, \"size\"); _Static_assert((__WCHAR_TYPE__)-1>0, \"unsigned\"); int main(void){return 0;}");
    assert!(output.status.success(), "{:?}", output);
}

#[test]
fn x87_values_report_the_registered_front_end_code() {
    let output = run(
        &["--check", TARGET, "/dev/stdin"],
        "long double x=1.L; int main(void){return 0;}",
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("E2970"),
        "{:?}",
        output
    );
    let output = run(
        &["--check", TARGET, "/dev/stdin"],
        "int main(void){return sizeof(long double)==16 ? 0 : 1;}",
    );
    assert!(output.status.success(), "{:?}", output);
}

#[test]
fn proof_required_refuses_the_target_before_export_or_output() {
    let directory = std::env::temp_dir().join(format!("evocc-x86-proof-{}", std::process::id()));
    assert!(!directory.exists());
    let proof = format!("--proof-required={}", directory.display());
    for source in ["int f(int x){return x;}", "not C"] {
        let output = run(
            &[
                "--emit=asm",
                TARGET,
                &proof,
                "--core-entry=f",
                "-O0",
                "-fno-builtin",
                "/dev/stdin",
            ],
            source,
        );
        assert_eq!(output.status.code(), Some(6), "{:?}", output);
        assert!(output.stdout.is_empty());
        assert!(!directory.exists());
        assert!(String::from_utf8_lossy(&output.stderr).contains("x86_64-unknown-linux-gnu"));
    }
}

#[test]
fn arm_options_are_not_silently_accepted_for_x86_64() {
    for option in [
        "--isel-opt=constants",
        "--regalloc-opt=copy-hints",
        "--frame-opt=paired-saves",
        "-mgeneral-regs-only",
        "-mbranch-protection=none",
        "-mstrict-align",
        "-ffixed-x18",
        "-mcmodel=tiny",
        "-mstack-protector-guard=sysreg",
    ] {
        for args in [
            vec!["-E", option, TARGET, "/dev/stdin"],
            vec!["-E", TARGET, option, "/dev/stdin"],
        ] {
            let output = run(&args, "int x;");
            assert_eq!(output.status.code(), Some(1), "{option}: {:?}", output);
            assert!(output.stdout.is_empty());
            assert!(
                String::from_utf8_lossy(&output.stderr).contains(option),
                "{:?}",
                output
            );
        }
    }
    let output = run(&["-E", TARGET, "-mcmodel=small", "/dev/stdin"], "int x;");
    assert!(output.status.success(), "{:?}", output);
}
