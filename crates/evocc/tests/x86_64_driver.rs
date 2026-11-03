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
fn x87_values_are_checked_and_computed() {
    // The interpreter computes with the x87 format: 3 * (1/3) rounds to 1
    // and 12 * (1/3) rounds to 4, though both products are inexact.
    let source = concat!(
        "long double x = 1.L;\n",
        "int main(void) {\n",
        "  long double third = x / 3;\n",
        "  if (third * 3 != x) return 1;\n",
        "  if (sizeof(third) != 16) return 2;\n",
        "  if ((double)third != 0x1.5555555555555p-2) return 3;\n",
        "  return (int)(third * 12);\n",
        "}\n",
    );
    let output = run(&["--check", TARGET, "/dev/stdin"], source);
    assert!(output.status.success(), "{:?}", output);
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("main returned 4"),
        "{:?}",
        output
    );
    let output = run(
        &["--check", TARGET, "/dev/stdin"],
        "int main(void){return sizeof(long double)==16 ? 0 : 1;}",
    );
    assert!(output.status.success(), "{:?}", output);
}

/// GCC 14 and Clang 19 read a volatile `long double` with one `fldt` and write
/// it with one `fstpt`. A plain access moves the ten bytes through an XMM
/// register and keeps every bit.
#[test]
fn a_volatile_long_double_is_read_and_written_with_one_x87_instruction() {
    let source = concat!(
        "volatile long double v;\n",
        "long double rd(void) { return v; }\n",
        "void wr(long double x) { v = x; }\n",
        "long double plain_rd(long double *p) { return *p; }\n",
        "void plain_wr(long double *p, long double x) { *p = x; }\n",
    );
    for level in ["-O0", "-O2"] {
        let output = run(&["--emit=asm", TARGET, level, "/dev/stdin"], source);
        assert!(output.status.success(), "{level}: {output:?}");
        let assembly = String::from_utf8(output.stdout).unwrap();
        // The text of one function, from its label to its `.size` directive.
        let function = |name: &str| {
            let start = assembly.find(&format!("\n{name}:\n")).unwrap() + 1;
            let end = start + assembly[start..].find(&format!(".size {name},")).unwrap();
            &assembly[start..end]
        };
        let (rd, wr) = (function("rd"), function("wr"));
        assert_eq!(rd.matches("fldt 0(").count(), 1, "{level}: {rd}");
        assert!(
            !rd.contains("pinsrw") && !rd.contains("movq 0("),
            "{level}: {rd}"
        );
        assert_eq!(wr.matches("fstpt 0(").count(), 1, "{level}: {wr}");
        assert!(
            !wr.contains("pextrw") && !wr.contains("movw"),
            "{level}: {wr}"
        );
        let (plain_rd, plain_wr) = (function("plain_rd"), function("plain_wr"));
        assert!(!plain_rd.contains("fldt 0("), "{level}: {plain_rd}");
        assert!(plain_rd.contains("pinsrw $4, 8("), "{level}: {plain_rd}");
        assert!(!plain_wr.contains("fstpt 0("), "{level}: {plain_wr}");
        assert!(
            plain_wr.contains("pextrw $4,") && plain_wr.contains("movw %r10w, 8("),
            "{level}: {plain_wr}"
        );
    }
}

#[test]
fn the_double_limits_of_float_h_are_constants_of_type_double() {
    // GCC defines each as ((double)...L); the cast gives the double that the
    // literal rounds to through the x87 format, and no long double value remains.
    let source = concat!(
        "int main(void) {\n",
        "  if (__DBL_EPSILON__ != 0x1p-52) return 1;\n",
        "  if (__DBL_MAX__ != 0x1.fffffffffffffp+1023) return 2;\n",
        "  if (__DBL_MIN__ != 0x1p-1022) return 3;\n",
        "  if (__DBL_DENORM_MIN__ != 0x1p-1074) return 4;\n",
        "  if (__FLT_EPSILON__ != 0x1p-23f || __FLT_MAX__ != 0x1.fffffep+127f) return 5;\n",
        "  return 0;\n",
        "}\n",
    );
    let output = run(&["--check", TARGET, "/dev/stdin"], source);
    assert!(output.status.success(), "{:?}", output);
    assert!(String::from_utf8_lossy(&output.stdout).contains("main returned 0"));
    let output = run(
        &["-fsyntax-only", TARGET, "-x", "c", "/dev/stdin"],
        "#include <float.h>\ndouble f(void) { return DBL_MAX - DBL_EPSILON * DBL_MIN + DBL_TRUE_MIN; }\n",
    );
    assert!(output.status.success(), "{:?}", output);
    // The long double limit is a value of the x87 format.
    let output = run(
        &["--check", TARGET, "/dev/stdin"],
        "int main(void){return __LDBL_EPSILON__ > 0 && __LDBL_EPSILON__ < 1e-18L;}",
    );
    assert!(output.status.success(), "{:?}", output);
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("main returned 1"),
        "{:?}",
        output
    );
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

/// Compile each program for x86-64 with its own options, link it in the amd64
/// image and return the exit status of each, in order. `expect` pairs each
/// program with the status that GCC 14 gives it.
fn run_programs(label: &str, programs: &[(&str, &[&str], &str, i32)]) {
    let directory = std::env::temp_dir().join(format!("evocc-x86-{label}-{}", std::process::id()));
    assert!(!directory.exists());
    std::fs::create_dir(&directory).unwrap();
    let mut script = String::from("set +e\nfail=0\n");
    for (name, options, source, expected) in programs {
        let mut args = vec![TARGET, "--emit=asm"];
        args.extend(*options);
        args.push("/dev/stdin");
        let output = run(&args, source);
        assert!(output.status.success(), "{name}: {output:?}");
        assert_eq!(
            run(&args, source).stdout,
            output.stdout,
            "{name}: determinism"
        );
        std::fs::write(directory.join(format!("{name}.c")), source).unwrap();
        std::fs::write(directory.join(format!("{name}.s")), output.stdout).unwrap();
        // The LLVM assembler on the host accepts the same text as GNU as.
        let llvm = Command::new("clang")
            .args(["-target", "x86_64-unknown-linux-gnu", "-c"])
            .arg(directory.join(format!("{name}.s")))
            .arg("-o")
            .arg(directory.join(format!("{name}.llvm.o")))
            .output()
            .unwrap();
        assert!(
            llvm.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&llvm.stderr)
        );
        script.push_str(&format!(
            "gcc-14 -pthread {name}.s -o {name}.evocc -lm || {{ echo \"LINK {name}\"; fail=1; }}\n\
             ./{name}.evocc > {name}.out 2>&1; status=$?\n\
             echo \"{name} status=$status want={expected}\"\n\
             [ $status -eq {expected} ] || fail=1\n\
             gcc-14 -O0 -pthread {name}.c -o {name}.gcc -lm 2>/dev/null && {{ ./{name}.gcc > /dev/null 2>&1; echo \"{name} gcc=$?\"; }}\n"
        ));
    }
    script.push_str("exit $fail\n");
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
    assert!(
        output.status.success(),
        "{stdout}\n{}\nretained {}",
        String::from_utf8_lossy(&output.stderr),
        directory.display()
    );
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn memory_c_runs_with_dynamic_frames_atomics_and_fences() {
    run_programs(
        "memory",
        &[
            (
                "dynamic",
                &[],
                "long ten(long a,long b,long c,long d,long e,long f,long g,long h,long i,long j) { return a+b+c+d+e+f+g+h+i+j; }\n\
                 long vla(int n) { long a[n]; for (int i = 0; i < n; i++) a[i] = i; long s = ten(1,2,3,4,5,6,7,8,9,10); for (int i = 0; i < n; i++) s += a[i]; return s; }\n\
                 long loop(void) { long total = 0; for (int i = 0; i < 100000; i++) { char buf[(i & 3) * 4096 + 4096]; buf[0] = (char)i; buf[sizeof buf - 1] = 1; total += buf[0] + buf[sizeof buf - 1]; } return total; }\n\
                 long both(int n) { long *p = __builtin_alloca(n * 8); for (int i = 0; i < n; i++) p[i] = i * 3; long s = 0; for (int i = 0; i < n; i++) s += p[i]; return s; }\n\
                 long spilled(long a, long b, long c, long d, long e, long f, int n) { long x[n]; long u = a*b, v = b*c, w = c*d, y = d*e, z = e*f, t = f*a; for (int i = 0; i < n; i++) x[i] = u + i; return ten(u, v, w, y, z, t, x[n-1], a, b, c) + u + v + w + y + z + t; }\n\
                 int main(void) { return vla(10) == 100 && loop() == 54608 && both(7) == 63 && spilled(1,2,3,4,5,6,5) == 164 ? 0 : 1; }\n",
                0,
            ),
            (
                "atomic",
                &[],
                "static int ok(int c) { return c ? 0 : 1; }\n\
                 int main(void) {\n\
                   int i = 5; long l = -7; unsigned char b = 250; unsigned short h = 65530; int bad = 0;\n\
                   bad |= ok(__atomic_fetch_add(&i, 3, __ATOMIC_SEQ_CST) == 5 && i == 8);\n\
                   bad |= ok(__atomic_fetch_sub(&l, 3, __ATOMIC_ACQ_REL) == -7 && l == -10);\n\
                   bad |= ok(__atomic_fetch_add(&b, 10, __ATOMIC_RELAXED) == 250 && b == 4);\n\
                   bad |= ok(__atomic_fetch_or(&h, 0xf, __ATOMIC_SEQ_CST) == 65530 && h == 65535);\n\
                   bad |= ok(__atomic_fetch_and(&i, 12, __ATOMIC_SEQ_CST) == 8 && i == 8);\n\
                   bad |= ok(__atomic_fetch_xor(&i, 9, __ATOMIC_SEQ_CST) == 8 && i == 1);\n\
                   bad |= ok(__atomic_fetch_nand(&i, 3, __ATOMIC_SEQ_CST) == 1 && i == -2);\n\
                   bad |= ok(__atomic_exchange_n(&l, 99, __ATOMIC_SEQ_CST) == -10 && l == 99);\n\
                   { long e = 99; bad |= ok(__atomic_compare_exchange_n(&l, &e, 5, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST) && l == 5); }\n\
                   { long e = 6; bad |= ok(!__atomic_compare_exchange_n(&l, &e, 9, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST) && e == 5 && l == 5); }\n\
                   __atomic_store_n(&i, 77, __ATOMIC_SEQ_CST); bad |= ok(__atomic_load_n(&i, __ATOMIC_ACQUIRE) == 77);\n\
                   __atomic_store_n(&b, 3, __ATOMIC_RELEASE); bad |= ok(__atomic_load_n(&b, __ATOMIC_RELAXED) == 3);\n\
                   __sync_synchronize(); __atomic_thread_fence(__ATOMIC_SEQ_CST);\n\
                   bad |= ok(__sync_fetch_and_add(&i, 1) == 77 && __sync_val_compare_and_swap(&i, 78, 80) == 78 && i == 80);\n\
                   return bad;\n\
                 }\n",
                0,
            ),
            (
                "aligned",
                &[],
                "long probe(void *p, unsigned long mask) { return ((unsigned long)p & mask) == 0; }\n\
                 long keep(long a, long b, long c) { return a + b + c; }\n\
                 long frame(void) { _Alignas(64) char a[64]; _Alignas(32) long b = 5; long c = keep(1, 2, 3); a[0] = 7; return probe(a, 63) && probe(&b, 31) && b == 5 && a[0] == 7 && c == 6; }\n\
                 int main(void) { return frame() ? 0 : 1; }\n",
                0,
            ),
            (
                "fence",
                &[],
                "int flag; int main(void) { flag = 1; __sync_synchronize(); __asm__ volatile(\"\" ::: \"memory\"); return flag == 1 ? 0 : 1; }\n",
                0,
            ),
        ],
    );
}

/// An internal function that reads no parameter gets a zero for it at each
/// call. The zero is made before the marker of the argument placement, which
/// stays beside the call.
#[test]
fn a_zeroed_unused_argument_leaves_the_placement_beside_its_call() {
    let source = "int printf(const char *, ...);\n\
                  static void P(unsigned long s) { printf(\"%lu\\n\", s); }\n\
                  void t0(void) { P(3); }\n";
    let output = run(&[TARGET, "--emit=asm", "/dev/stdin"], source);
    assert!(output.status.success(), "{output:?}");
    let assembly = String::from_utf8(output.stdout).unwrap();
    assert!(assembly.contains("call printf@PLT"), "{assembly}");
}

/// The programs of the RISC-V64 lane have no target in them. `fenv` sets each
/// rounding mode of C and reads the flags that strict operations raise,
/// `varargs` calls `snprintf` and `vsnprintf` with doubles, integers, an
/// `__int128` and a forwarded and copied `va_list`, and `floats` converts and
/// compares in both formats. The statuses are those of GCC 14 on x86-64.
#[test]
fn floating_and_variadic_programs_end_as_gcc_14_ends_them() {
    let floats = format!(
        "{}{}",
        include_str!("../../../tests/riscv64/programs/floats.c"),
        include_str!("../../../tests/riscv64/programs/floats_extern.c")
    );
    run_programs(
        "floating",
        &[
            (
                "fenv",
                &[],
                include_str!("../../../tests/riscv64/programs/fenv.c"),
                224,
            ),
            (
                "varargs",
                &[],
                include_str!("../../../tests/riscv64/programs/varargs.c"),
                234,
            ),
            ("floats", &[], &floats, 225),
            (
                // A main that calls one function that makes variadic calls.
                "one_call",
                &[],
                "int printf(const char *, ...);\n\
                 static void P(const char *n, unsigned long s, unsigned long a) { printf(\"%s %lu %lu\\n\", n, s, a); }\n\
                 static void O(const char *n, unsigned long o) { printf(\" %s @%lu\\n\", n, o); }\n\
                 static void t0(void) { P(\"r0\", 3, 1); O(\"m0\", 0); }\n\
                 int main(void) { t0(); return 0; }\n",
                0,
            ),
            (
                "stack_floats",
                &[],
                "double many(double a, double b, double c, double d, double e, double f, double g, double h, double i, double j, float k, long l, float m) { return a + b + c + d + e + f + g + h + i + j + k + l + m; }\n\
                 typedef struct { float a, b, c; } F3; typedef struct { double d; long l; } DL;\n\
                 F3 mk(float x) { F3 r = { x, x + 1, x + 2 }; return r; }\n\
                 double use(DL a, F3 b, DL c) { return a.d + a.l + b.a + b.b + b.c + c.d + c.l; }\n\
                 int main(void) { F3 t = mk(1.5f); DL x = { 2.5, 3 }, y = { 4.5, 5 };\n\
                   return many(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11.5f, 12, 13.5f) == 92.0 && use(x, t, y) == 22.5 ? 0 : 1; }\n",
                0,
            ),
        ],
    );
}

#[test]
fn long_double_and_complex_programs_end_as_gcc_14_ends_them() {
    run_programs(
        "long_double",
        &[
            (
                // Values, calls, records, variadic arguments, glibc's printf, a
                // volatile access, pointer arithmetic and the three complex
                // types. Each return code names the check that failed.
                "values",
                &[],
                "int snprintf(char *, unsigned long, const char *, ...);\n\
                 int strcmp(const char *, const char *);\n\
                 long double id(long double x) { return x; }\n\
                 long double sum3(long double a, long double b, long double c) { return a + b - c; }\n\
                 struct R { long double x; int i; };\n\
                 struct R mk(long double x, int i) { struct R r = { x, i }; return r; }\n\
                 typedef struct { long double x; } W;\n\
                 W wrap(W w) { return w; }\n\
                 long double va(int n, ...) { __builtin_va_list ap; __builtin_va_start(ap, n); long double s = 0;\n\
                   while (n--) s += __builtin_va_arg(ap, long double); __builtin_va_end(ap); return s; }\n\
                 int main(void) {\n\
                   long double a = 1.5L, b = 100.25L, c = 0.5L;\n\
                   if (sum3(a, b, c) != 101.25L) return 1;\n\
                   if (id(a) * 2 != 3.0L) return 2;\n\
                   if ((long long)(b * 4) != 401LL) return 3;\n\
                   if ((unsigned long long)18446744073709551615.0L != 18446744073709551615ULL) return 4;\n\
                   if ((double)(1.0L / 3.0L) != 0x1.5555555555555p-2) return 5;\n\
                   if (1.0L / 3.0L == (long double)(1.0 / 3.0)) return 6;\n\
                   if (mk(a, 7).i != 7 || mk(a, 7).x != a) return 7;\n\
                   W w = { b }; if (wrap(w).x != b) return 8;\n\
                   if (va(3, a, b, c) != 102.25L) return 9;\n\
                   char buf[64]; snprintf(buf, sizeof buf, \"%Lf|%La\", c, a);\n\
                   if (strcmp(buf, \"0.500000|0xcp-3\")) return 10;\n\
                   volatile long double big = 1e4000L; if (!__builtin_isinf(big * big)) return 11;\n\
                   volatile long double v = 2.5L; v += 1; if (v != 3.5L) return 12;\n\
                   long double arr[3] = { 1, 2, 3 }; long double *p = arr + 2;\n\
                   if (*p - arr[0] != 2 || (char *)p - (char *)arr != 32) return 13;\n\
                   _Complex long double z = __builtin_complex(1.0L, 2.0L); z = z * z;\n\
                   if (__real__ z != -3.0L || __imag__ z != 4.0L) return 14;\n\
                   _Complex double d = __builtin_complex(3.0, 4.0); d = d / d;\n\
                   if (__real__ d != 1.0 || __imag__ d != 0.0) return 15;\n\
                   _Complex float f = __builtin_complex(1.0f, 1.0f); f = f * f;\n\
                   if (__real__ f != 0.0f || __imag__ f != 2.0f) return 16;\n\
                   union { long double x; unsigned long long w[2]; } u; u.x = -2.5L;\n\
                   if (u.w[0] != 0xa000000000000000ULL || (u.w[1] & 0xffff) != 0xc000) return 17;\n\
                   return 0; }\n",
                0,
            ),
            (
                // The result of a function, the sign of a zero and the order of a NaN.
                "special",
                &[],
                "long double neg(long double x) { return -x; }\n\
                 int sign(long double x) { return __builtin_signbit(x) != 0; }\n\
                 int main(void) {\n\
                   volatile long double zero = 0.0L, inf = __builtin_infl();\n\
                   long double nan = zero / zero;\n\
                   if (nan == nan || !(nan != nan)) return 1;\n\
                   if (!sign(neg(zero)) || sign(neg(neg(zero)))) return 2;\n\
                   if (!(inf > 1e4900L) || !(neg(inf) < 0)) return 3;\n\
                   if (!sign(nan)) return 4;\n\
                   return 0; }\n",
                0,
            ),
        ],
    );
}

#[test]
fn symbol_metadata_links_and_runs() {
    run_programs(
        "metadata",
        &[
            (
                "weak",
                &[],
                "int missing(void) __attribute__((weak));\n\
                 __attribute__((weak)) int defaulted(void) { return 5; }\n\
                 int main(void) { return missing == 0 && defaulted() == 5 ? 0 : 1; }\n",
                0,
            ),
            (
                "visibility",
                &[],
                "__attribute__((visibility(\"hidden\"))) int hidden_value = 7;\n\
                 __attribute__((visibility(\"hidden\"))) int hidden_fn(void) { return 9; }\n\
                 __attribute__((visibility(\"protected\"))) int protected_value = 3;\n\
                 int main(void) { return hidden_value == 7 && hidden_fn() == 9 && protected_value == 3 ? 0 : 1; }\n",
                0,
            ),
            (
                "alias",
                &[],
                "int impl(void) { return 11; }\n\
                 int alias_fn(void) __attribute__((alias(\"impl\")));\n\
                 int data_impl = 12;\n\
                 extern int data_alias __attribute__((alias(\"data_impl\")));\n\
                 int main(void) { return alias_fn() == 11 && data_alias == 12 ? 0 : 1; }\n",
                0,
            ),
            (
                "section",
                &[],
                "__attribute__((section(\".custom\"))) int custom_value = 13;\n\
                 __attribute__((section(\".fsec\"))) int in_section(void) { return custom_value; }\n\
                 int main(void) { return in_section() == 13 ? 0 : 1; }\n",
                0,
            ),
            (
                "constructors",
                &[],
                "static int order[4]; static int count;\n\
                 __attribute__((constructor(102))) static void second(void) { order[count++] = 2; }\n\
                 __attribute__((constructor(101))) static void first(void) { order[count++] = 1; }\n\
                 __attribute__((constructor)) static void last(void) { order[count++] = 3; }\n\
                 int main(void) { return order[0] == 1 && order[1] == 2 && order[2] == 3 && count == 3 ? 0 : 1; }\n",
                0,
            ),
            (
                "destructor",
                &[],
                "void _exit(int);\n\
                 __attribute__((destructor)) static void bye(void) { _exit(42); }\n\
                 int main(void) { return 0; }\n",
                42,
            ),
            (
                "patchable",
                &[],
                "__attribute__((patchable_function_entry(4, 1))) int patched(void) { return 17; }\n\
                 int main(void) { return patched() == 17 ? 0 : 1; }\n",
                0,
            ),
            (
                "sections",
                &["-ffunction-sections", "-fdata-sections"],
                "int a_value = 1; int b_value;\n\
                 int first(void) { return a_value; }\n\
                 int second(void) { return b_value + 2; }\n\
                 int main(void) { return first() + second() == 3 ? 0 : 1; }\n",
                0,
            ),
        ],
    );
    let patched = String::from_utf8(
        run(
            &[TARGET, "--emit=asm", "/dev/stdin"],
            "__attribute__((patchable_function_entry(4, 1))) int patched(void) { return 17; }\n",
        )
        .stdout,
    )
    .unwrap();
    let before_label = patched.split("patched:").next().unwrap();
    let after_label = patched.split("patched:").nth(1).unwrap();
    assert_eq!(before_label.matches("    nop\n").count(), 1, "{patched}");
    assert!(
        after_label
            .lines()
            .skip(1)
            .take(3)
            .all(|line| line.trim() == "nop"),
        "{patched}"
    );
    assert!(
        patched.contains("__patchable_function_entries"),
        "{patched}"
    );
    let hidden = String::from_utf8(
        run(
            &[TARGET, "--emit=asm", "/dev/stdin"],
            "__attribute__((visibility(\"hidden\"))) int hidden_fn(void) { return 9; }\n",
        )
        .stdout,
    )
    .unwrap();
    assert!(hidden.contains(".hidden hidden_fn"), "{hidden}");
}

#[test]
fn the_stack_protector_reads_the_glibc_canary() {
    let clean = "int sum(const char *s) { char buf[32]; int n = 0; for (; n < 31 && s[n]; n++) buf[n] = s[n]; buf[n] = 0; int t = 0; for (int i = 0; i < n; i++) t += buf[i]; return t; }\n\
                 int main(void) { return sum(\"abc\") == 294 ? 0 : 1; }\n";
    let smash = "void fill(char *p, int n) { for (int i = 0; i < n; i++) p[i] = (char)0x41; }\n\
                 int victim(void) { char buf[16]; fill(buf, 64); return buf[0]; }\n\
                 int main(void) { return victim(); }\n";
    let assembly = String::from_utf8(
        run(
            &[
                TARGET,
                "--emit=asm",
                "-fstack-protector-strong",
                "/dev/stdin",
            ],
            smash,
        )
        .stdout,
    )
    .unwrap();
    assert!(assembly.contains("%fs:40"), "{assembly}");
    assert!(assembly.contains("__stack_chk_fail"), "{assembly}");
    assert!(!assembly.contains("__stack_chk_guard"), "{assembly}");
    run_programs(
        "canary",
        &[
            ("clean", &["-fstack-protector-strong"], clean, 0),
            ("smash", &["-fstack-protector-strong"], smash, 134),
        ],
    );
}

#[test]
fn unwind_tables_let_glibc_walk_through_evocc_frames() {
    let program = "int backtrace(void **, int);\n\
                   void *frames[32];\n\
                   int depth_c(void) { return backtrace(frames, 32); }\n\
                   int depth_b(void) { int d = depth_c(); return d; }\n\
                   int depth_a(void) { int d = depth_b(); return d; }\n\
                   int main(void) { return depth_a() >= 5 ? 0 : 1; }\n";
    let assembly = String::from_utf8(
        run(
            &[
                TARGET,
                "--emit=asm",
                "-fasynchronous-unwind-tables",
                "/dev/stdin",
            ],
            program,
        )
        .stdout,
    )
    .unwrap();
    for directive in [
        ".cfi_startproc",
        ".cfi_def_cfa_offset 16",
        ".cfi_offset 6, -16",
        ".cfi_def_cfa_register 6",
        ".cfi_def_cfa 7, 8",
        ".cfi_endproc",
    ] {
        assert!(
            assembly.contains(directive),
            "missing {directive}\n{assembly}"
        );
    }
    run_programs(
        "unwind",
        &[("backtrace", &["-fasynchronous-unwind-tables"], program, 0)],
    );
}

#[test]
fn a_dynamic_frame_with_an_over_aligned_object_is_admitted() {
    let source = "int f(int n) { _Alignas(64) char fixed[64]; char *p = __builtin_alloca(n); p[0] = 1; fixed[0] = p[0]; return fixed[0]; }\n";
    let output = run(&[TARGET, "--emit=asm", "/dev/stdin"], source);
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8_lossy(&output.stdout);
    // The prologue aligns %rsp and keeps it below %rbp for the slots.
    assert!(
        text.contains("andq $-64, %rsp\n    movq %rsp, -8(%rbp)"),
        "{text}"
    );
    assert!(text.contains("movq -8(%rbp), %r11"), "{text}");
}
