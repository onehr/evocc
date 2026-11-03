//! Register variables in inline assembly on x86-64 (M6a). M5b admitted the
//! operand letters that bind a register (`a b c d S D`) and the clobbers by
//! name; a register variable (`register long r __asm__("rax")`) binds the
//! register of an operand the same way. Each program is built by EvoCC at -O0
//! and -O2 and by GCC 14 at -O0, and runs under Rosetta and under
//! `qemu-x86_64 -cpu qemu64`; every build prints the same bytes. A register
//! that EvoCC keeps for itself cannot be bound.

mod x86_64_lane;
use x86_64_lane::{amd64, compile, directory, evocc, expect_success, printed, qemu, TARGET};

/// A system call through register variables.
const SYSCALLS: &str = r#"
#include <stdio.h>
#include <unistd.h>
static long sys3(long n, long a, long b, long c)
{
    register long rax __asm__("rax") = n;
    register long rdi __asm__("rdi") = a;
    register long rsi __asm__("rsi") = b;
    register long rdx __asm__("rdx") = c;
    __asm__ volatile("syscall" : "+r"(rax) : "r"(rdi), "r"(rsi), "r"(rdx) : "rcx", "r11", "memory");
    return rax;
}
int main(void)
{
    static const char msg[] = "hello from syscall\n";
    long n = sys3(1, 1, (long)msg, sizeof msg - 1);
    printf("%ld %d\n", n, sys3(39, 0, 0, 0) == getpid());
    return 0;
}
"#;

/// Outputs, read-write operands, narrow names, a callee-saved register across
/// a call, a vector register, a pointer and a register variable that no
/// `asm` reads.
const VARIABLES: &str = r#"
#include <stdio.h>
__attribute__((noinline)) static long ext(long x) { return x * 2 + 1; }
static unsigned long tsc(void)
{
    register unsigned lo __asm__("rax");
    register unsigned hi __asm__("rdx");
    __asm__ volatile("rdtsc" : "=r"(lo), "=r"(hi));
    return ((unsigned long)hi << 32) | lo;
}
static void cpu(unsigned leaf, unsigned *out)
{
    register unsigned a __asm__("eax") = leaf;
    register unsigned b __asm__("ebx");
    register unsigned c __asm__("ecx") = 0;
    register unsigned d __asm__("edx");
    __asm__ volatile("cpuid" : "+r"(a), "=r"(b), "+r"(c), "=r"(d));
    out[0] = a; out[1] = b; out[2] = c; out[3] = d;
}
static long across(long x)
{
    register long k __asm__("r12") = x;
    long t = ext(x);
    __asm__ volatile("addq $1, %0" : "+r"(k));
    return k + t;
}
static long readwrite(long v)
{
    register long r __asm__("r13") = v;
    __asm__ volatile("leaq 5(%0), %0" : "+r"(r));
    return r;
}
static long mixed(long a, long b)
{
    register long r8v __asm__("r8") = a;
    register long r9v __asm__("r9") = b;
    long out;
    __asm__ volatile("leaq (%%r8,%%r9), %0" : "=r"(out) : "r"(r8v), "r"(r9v));
    return out + a;
}
static unsigned narrow(unsigned char c, unsigned short s)
{
    register unsigned char rc __asm__("al") = c;
    register unsigned short rs __asm__("cx") = s;
    unsigned out;
    __asm__ volatile("movzbl %%al, %0; movzwl %%cx, %%edx; addl %%edx, %0" : "=&r"(out) : "q"(rc), "r"(rs) : "edx");
    return out;
}
static double root(double x)
{
    register double d __asm__("xmm1") = x;
    __asm__("sqrtsd %0, %0" : "+x"(d));
    return d;
}
static long pointer(long *p)
{
    register long *rp __asm__("rsi") = p;
    long out;
    __asm__ volatile("movq (%1), %0" : "=r"(out) : "r"(rp));
    return out;
}
static long unused_variable(long x)
{
    register long never __asm__("rbx") = x;
    return never + 1;
}
int main(void)
{
    unsigned id[4];
    long cell = 77;
    unsigned long a = tsc(), b = tsc();
    cpu(0, id);
    printf("tsc %d cpu %.4s%.4s%.4s\n", b >= a, (char *)&id[1], (char *)&id[3], (char *)&id[2]);
    printf("across %ld readwrite %ld mixed %ld narrow %u\n", across(8), readwrite(30), mixed(3, 4), narrow(200, 4000));
    printf("root %g pointer %ld unused %ld\n", root(2.25), pointer(&cell), unused_variable(5));
    return 0;
}
"#;

const PROGRAMS: &[(&str, &str)] = &[("syscalls", SYSCALLS), ("variables", VARIABLES)];

#[test]
fn register_variables_run_as_gcc_14_runs_them() {
    let directory = directory("register-variables");
    let mut build = String::from("set +e\nfail=0\n");
    for (name, source) in PROGRAMS {
        std::fs::write(directory.join(format!("{name}.c")), source).unwrap();
        for level in ["-O0", "-O2"] {
            compile(&directory, &format!("{name}{level}"), &[level], source);
        }
        build.push_str(&format!(
            "gcc-14 -O0 {name}.c -o {name}.gcc || fail=1\n\
             gcc-14 -O0 -static {name}.c -o {name}.gcc.static || fail=1\n\
             for l in -O0 -O2; do\n\
               gcc-14 {name}$l.s -o {name}$l.evocc || fail=1\n\
               gcc-14 -static {name}$l.s -o {name}$l.evocc.static || fail=1\n\
             done\n\
             ./{name}.gcc > {name}.gcc.rosetta 2>&1\n\
             ./{name}-O0.evocc > {name}-O0.rosetta 2>&1\n\
             ./{name}-O2.evocc > {name}-O2.rosetta 2>&1\n"
        ));
    }
    build.push_str("exit $fail\n");
    expect_success("build and Rosetta", &amd64(&directory, &build), &directory);
    let mut qemu_script = String::new();
    for (name, _) in PROGRAMS {
        qemu_script.push_str(&format!(
            "qemu-x86_64 -cpu qemu64 ./{name}.gcc.static > {name}.gcc.qemu 2>&1\n\
             qemu-x86_64 -cpu qemu64 ./{name}-O0.evocc.static > {name}-O0.qemu 2>&1\n\
             qemu-x86_64 -cpu qemu64 ./{name}-O2.evocc.static > {name}-O2.qemu 2>&1\n"
        ));
    }
    qemu_script.push_str("true\n");
    expect_success("QEMU", &qemu(&directory, &qemu_script), &directory);
    for (name, _) in PROGRAMS {
        for runtime in ["rosetta", "qemu"] {
            let oracle = printed(&directory, &format!("{name}.gcc.{runtime}"));
            assert!(
                oracle.contains(' '),
                "{name} {runtime}: GCC printed {oracle:?}"
            );
            for level in ["-O0", "-O2"] {
                assert_eq!(
                    printed(&directory, &format!("{name}{level}.{runtime}")),
                    oracle,
                    "{name} {level} {runtime}; retained {}",
                    directory.display()
                );
            }
        }
    }
    std::fs::remove_dir_all(directory).unwrap();
}

/// A register that allocation never assigns, a width of a register that no
/// register variable names in GCC 14, and a register that is also a clobber
/// are refused with E3021 and a reason that names the register.
#[test]
fn a_register_variable_outside_the_subset_is_refused_with_a_code_and_a_reason() {
    let binding = |name: &str, ty: &str, letter: &str| {
        format!("{ty} f({ty} x) {{ register {ty} r __asm__(\"{name}\") = x; __asm__ volatile(\"\" : \"+{letter}\"(r)); return r; }}\n")
    };
    let refused: Vec<(String, &str)> = vec![
        (binding("rsp", "long", "r"), "rsp"),
        (binding("rbp", "long", "r"), "rbp"),
        (binding("r10", "long", "r"), "r10"),
        (binding("r11", "long", "r"), "r11"),
        (binding("xmm14", "double", "x"), "xmm14"),
        (binding("xmm15", "double", "x"), "xmm15"),
        (binding("st", "long", "r"), "st"),
        (binding("bogus", "long", "r"), "bogus"),
        (binding("rax", "double", "x"), "rax"),
        (binding("xmm1", "long", "r"), "xmm1"),
        (
            "long f(long x) { register long r __asm__(\"rax\") = x; __asm__ volatile(\"\" : \"+r\"(r) :: \"rax\"); return r; }\n"
                .to_owned(),
            "clobbered",
        ),
    ];
    for (source, reason) in refused {
        let output = evocc(&[TARGET, "--emit=asm", "/dev/stdin"], &source);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{source}: {stderr}");
        assert!(
            stderr.contains("error[E3021]"),
            "{source}: expected E3021, got {stderr}"
        );
        assert!(
            stderr.contains(reason),
            "{source}: expected the reason {reason:?}, got {stderr}"
        );
    }
}

/// A file-scope register variable is an implicit `asm` that reads and writes
/// its register with `movq` (EvoIR 10.1.18), at the width of a `long` and of
/// an `int`. The base wrote the `mov` of AArch64 for it, which no assembler of
/// x86-64 takes. A register that allocation never assigns and a vector
/// register are refused.
#[test]
fn a_file_scope_register_variable_reads_and_writes_its_register() {
    let directory = directory("register-global");
    let source = "register long g __asm__(\"r12\");\nregister int h __asm__(\"ebx\");\n\
                  long get(void) { return g; }\nvoid set(long x) { g = x; }\n\
                  int geth(void) { return h; }\nvoid seth(int x) { h = x; }\n";
    for level in ["-O0", "-O2"] {
        // compile() assembles the text with the LLVM assembler.
        compile(&directory, &format!("global{level}"), &[level], source);
        let text = printed(&directory, &format!("global{level}.s"));
        for wanted in ["movq %r12, %", ", %r12", "movq %rbx, %", ", %rbx"] {
            assert!(
                text.contains(wanted),
                "{level}: {wanted:?} missing in {text}"
            );
        }
        assert!(
            !text.contains("mov %") && !text.contains(", r12"),
            "{level}: {text}"
        );
    }
    for name in ["rsp", "r10", "xmm1", "bogus"] {
        let source =
            format!("register long g __asm__(\"{name}\");\nlong get(void) {{ return g; }}\n");
        let output = evocc(&[TARGET, "--emit=asm", "/dev/stdin"], &source);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{name}: {stderr}");
        assert!(
            stderr.contains("error[E3021]") && stderr.contains(name),
            "{name}: {stderr}"
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}
