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
fn character_defaults_and_overrides_follow_each_target() {
    for (target, default_signed) in [
        ("--target=aarch64-apple-darwin", true),
        ("--target=aarch64-unknown-linux-gnu", false),
        (TARGET, true),
    ] {
        for (flags, signed) in [
            (vec![], default_signed),
            (vec!["-fsigned-char"], true),
            (vec!["-funsigned-char"], false),
            (vec!["-fsigned-char", "-funsigned-char"], false),
            (vec!["-funsigned-char", "-fsigned-char"], true),
        ] {
            let source = format!(
                "#if {}defined(__CHAR_UNSIGNED__)\n#error char macro\n#endif\n_Static_assert(((char)-1 < 0) == {}, \"char type\");\nint main(void){{return 0;}}\n",
                if signed { "" } else { "!" },
                u8::from(signed)
            );
            let mut args = vec!["--check", target];
            args.extend(&flags);
            args.push("/dev/stdin");
            let output = run(&args, &source);
            assert!(output.status.success(), "{target} {flags:?}: {output:?}");
            assert!(String::from_utf8_lossy(&output.stdout).contains("main returned 0"));
        }
    }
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
fn x87_zero_initialization_is_valid_integer_storage() {
    let directory = std::env::temp_dir().join(format!("evocc-x87-storage-{}", std::process::id()));
    assert!(!directory.exists());
    std::fs::create_dir(&directory).unwrap();
    for (index, (declaration, pointer, count)) in [
        ("long double x=0.L;", "&x", 1),
        ("long double x={};", "&x", 1),
        ("long double x[2]={0};", "x", 2),
        ("struct { char a; long double value; char b; } x={.a=3,.b=7}; if(x.a!=3 || x.b!=7) return 2;", "&x.value", 1),
    ].into_iter().enumerate() {
        let source = format!("int main(void){{{declaration} unsigned char *p=(unsigned char *)({pointer}); int i,j; for(j=0;j<{count};j++) for(i=0;i<10;i++) if(p[j*16+i]) return 1; return 0;}}\n");
        let checked = run(&["--check", TARGET, "/dev/stdin"], &source);
        assert!(checked.status.success(), "case {index}: {checked:?}");
        assert!(String::from_utf8_lossy(&checked.stdout).contains("main returned 0"));
        let assembly = run(&["--emit=asm", TARGET, "/dev/stdin"], &source);
        assert!(assembly.status.success(), "case {index}: {assembly:?}");
        std::fs::write(directory.join(format!("{index}.s")), assembly.stdout).unwrap();
    }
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
        .args([
            "-w",
            "/work",
            "evo-nexlab-amd64:sealed",
            "sh",
            "-ec",
            "for s in 0 1 2 3; do gcc-14 $s.s -o run; ./run; done",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{output:?}; retained {}",
        directory.display()
    );
    std::fs::remove_dir_all(directory).unwrap();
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

#[test]
fn integer_c_runs_with_calls_frames_and_a_checked_trap() {
    let directory = std::env::temp_dir().join(format!("evocc-x86-c-{}", std::process::id()));
    assert!(!directory.exists());
    std::fs::create_dir(&directory).unwrap();
    let sources = [
        ("calls", "long sum(long a,long b,long c,long d,long e,long f,long g,long h) { return a+b+c+d+e+f+g+h; } long indirect(long (*f)(long,long,long,long,long,long,long,long)) { return f(1,2,3,4,5,6,7,8); } int main(void) { long a[3]={1,2,3}; for(int i=0;i<3;++i)a[i]+=i; return indirect(sum)==36 && a[2]==5 ? 0:1; }"),
        ("pair", "unsigned __int128 f(unsigned __int128 a,unsigned __int128 b) { return (a+b)*(a-b); } int main(void) { unsigned __int128 a=((unsigned __int128)1<<90)+3,b=9; return f(a,b)==a*a-b*b ? 0:1; }"),
        ("trap", "int divide(int a,int b){return a/b;} int main(void){return divide(7,0);}"),
    ];
    for (name, source) in sources {
        if name != "trap" {
            let checked = run(&["--check", TARGET, "/dev/stdin"], source);
            assert!(checked.status.success(), "{name}: {checked:?}");
        }
        let output = run(&[TARGET, "--emit=asm", "/dev/stdin"], source);
        assert!(output.status.success(), "{name}: {output:?}");
        assert_eq!(
            run(&[TARGET, "--emit=asm", "/dev/stdin"], source).stdout,
            output.stdout
        );
        let assembly = String::from_utf8(output.stdout).unwrap();
        assert!(assembly.contains("x86_64-unknown-linux-gnu"));
        assert!(assembly.contains(concat!(
            ".ident \"EvoCC ",
            env!("CARGO_PKG_VERSION"),
            " x86_64-unknown-linux-gnu\""
        )));
        assert!(!assembly.contains("brk #"));
        if name == "trap" {
            assert!(assembly.contains("ud1l 3002(%eax), %eax"));
        }
        std::fs::write(directory.join(format!("{name}.s")), assembly).unwrap();
    }
    let output = Command::new("/usr/local/bin/container")
        .args(["run", "--rm", "--platform", "linux/amd64", "--network", "none", "--cpus", "2", "--memory", "2G", "-v"])
        .arg(format!("{}:/work", directory.display()))
        .args(["-w", "/work", "evo-nexlab-amd64:sealed", "sh", "-ec",
            "for name in calls pair trap; do gcc-14 \"$name.s\" -o \"$name\"; done; ./calls; ./pair; set +e; ./trap; status=$?; echo trap=$status; test $status -eq 132"])
        .output().unwrap();
    assert!(
        output.status.success(),
        "{output:?}; retained {}",
        directory.display()
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("trap=132"));
    std::fs::remove_dir_all(directory).unwrap();
}
