//! Named registers in inline assembly on RISC-V64 (M6a): the clobber of a
//! register and the register variable. GCC 14 is the oracle: every build of a
//! program prints the same bytes. The source spells a register by its ABI name
//! (`a0`, `s1`, `fa0`) or by its number (`x10`, `f10`). A register that EvoCC
//! keeps for itself (`t0` to `t3`, `s0`, `sp`, `gp`, `tp`, `zero`) cannot be
//! bound, `s0` cannot be clobbered, and a name of another target is refused.

mod riscv64_lane;
use riscv64_lane as lane;

/// Linux system calls through register variables, spelled by ABI name and by
/// number.
const SYSCALLS: &str = r#"
#include <stdio.h>
#include <unistd.h>
static long sys3(long n, long x, long y, long z)
{
    register long a7 __asm__("a7") = n;
    register long a0 __asm__("a0") = x;
    register long a1 __asm__("a1") = y;
    register long a2 __asm__("a2") = z;
    __asm__ volatile("ecall" : "+r"(a0) : "r"(a1), "r"(a2), "r"(a7) : "memory");
    return a0;
}
static long sys3_numbers(long n, long x, long y, long z)
{
    register long r17 __asm__("x17") = n;
    register long r10 __asm__("x10") = x;
    register long r11 __asm__("x11") = y;
    register long r12 __asm__("x12") = z;
    __asm__ volatile("ecall" : "+r"(r10) : "r"(r11), "r"(r12), "r"(r17) : "memory");
    return r10;
}
int main(void)
{
    static const char msg[] = "hello from ecall\n";
    long n = sys3(64, 1, (long)msg, sizeof msg - 1);
    long m = sys3_numbers(64, 1, (long)msg, 5);
    printf("\n%ld %ld %d %d\n", n, m, sys3(172, 0, 0, 0) == getpid(), sys3_numbers(172, 0, 0, 0) == getpid());
    return 0;
}
"#;

/// Clobbers of saved, temporary, argument and reserved registers, and of
/// floating-point registers, while values live across the `asm` and across
/// a call of the function that has it.
const CLOBBERS: &str = r#"
#include <stdio.h>
__attribute__((noinline)) static long clob(long x, long y)
{
    long r1 = x * 3, r2 = y * 5, r3 = x + y, r4 = x ^ y, r5 = x - y;
    __asm__ volatile("li s1, 17\n\tli t0, 34\n\tli a3, 51\n\tli t4, 68\n\tli s11, 85\n\tli a4, 102\n\tli t6, 119\n\tli x30, 1"
                     ::: "s1", "t0", "a3", "t4", "s11", "a4", "t6", "x30", "memory");
    return r1 + r2 * 3 + r3 * 5 + r4 * 7 + r5 * 11 + x * 13 + y * 17;
}
__attribute__((noinline)) static long numbers(long x)
{
    long keep = x * 9;
    __asm__ volatile("li x10, 5\n\tli x28, 6" ::: "x10", "x28", "x5", "cc");
    return keep + x;
}
__attribute__((noinline)) static long link(long x)
{
    long keep = x * 7;
    __asm__ volatile("nop" ::: "ra");
    return keep;
}
__attribute__((noinline)) static double fclob(double a, double b)
{
    double c = a * b, d = a + b;
    __asm__ volatile("fmv.d.x ft3, zero\n\tfmv.d.x fs0, zero\n\tfmv.d.x fa5, zero\n\tfmv.d.x f28, zero" ::: "ft3", "fs0", "fa5", "f28");
    return c * 3.0 + d * 5.0 + a;
}
__attribute__((noinline)) static long keeper(long a, long b, long c, long d, long e, long f, long g, long h, long i, long j, long k)
{
    long t1 = a * 3, t2 = b * 5, t3 = c * 7, t4 = d * 11, t5 = e * 13, t6 = f * 17, t7 = g * 19, t8 = h * 23, t9 = i * 29, t10 = j * 31, t11 = k * 37;
    long r = clob(t1, t2) + numbers(t3) + link(t4);
    return r + t1 + t2 + t3 + t4 + t5 + t6 + t7 + t8 + t9 + t10 + t11;
}
__attribute__((noinline)) static double fkeeper(double a, double b, double c, double d, double e)
{
    double t1 = a * 3.0, t2 = b * 5.0, t3 = c * 7.0, t4 = d * 11.0, t5 = e * 13.0;
    double r = fclob(t1, t2);
    return r + t1 + t2 + t3 + t4 + t5;
}
int main(void)
{
    printf("clob %ld\n", clob(10, 3));
    printf("numbers %ld link %ld\n", numbers(4), link(6));
    printf("fclob %g\n", fclob(1.5, 2.25));
    printf("keeper %ld\n", keeper(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11));
    printf("fkeeper %g\n", fkeeper(1.5, 2.5, 3.5, 4.5, 5.5));
    return 0;
}
"#;

/// Register variables as outputs, as read-write operands, across a call, with
/// pointers and narrow types, and in the link register.
const VARIABLES: &str = r#"
#include <stdio.h>
__attribute__((noinline)) static long ext(long x) { return x * 2 + 1; }
static long outputs(long x)
{
    register long o0 __asm__("a0");
    register long o1 __asm__("a1");
    __asm__ volatile("li a0, 7\n\tli a1, 9" : "=r"(o0), "=r"(o1));
    return o0 * 10 + o1 + x;
}
static long readwrite(long v)
{
    register long r __asm__("s2") = v;
    __asm__ volatile("addi s2, s2, 5" : "+r"(r));
    return r;
}
static long across(long x)
{
    register long k __asm__("s3") = x;
    long t = ext(x);
    __asm__ volatile("addi s3, s3, 1" : "+r"(k));
    return k + t;
}
static long mixed(long a, long b)
{
    register long r6 __asm__("a6") = a;
    register long r5 __asm__("t4") = b;
    long free_out;
    __asm__ volatile("add %0, a6, t4" : "=r"(free_out) : "r"(r6), "r"(r5));
    return free_out + a;
}
static long link_register(long v)
{
    register long r __asm__("ra") = v;
    __asm__ volatile("addi ra, ra, 3" : "+r"(r));
    return r;
}
static long pointer_and_integer(int *p, long s)
{
    register int *rp __asm__("a4") = p;
    register long rs __asm__("t5") = s;
    long out;
    __asm__ volatile("lw %0, 0(a4)\n\tadd %0, %0, t5" : "=r"(out) : "r"(rp), "r"(rs));
    return out;
}
static long unused_variable(long x)
{
    register long never __asm__("s4") = x;
    return never + 1;
}
int main(void)
{
    int cell = 40;
    printf("outputs %ld readwrite %ld across %ld\n", outputs(100), readwrite(30), across(8));
    printf("mixed %ld link %ld integer %ld unused %ld\n", mixed(3, 4), link_register(10), pointer_and_integer(&cell, -3), unused_variable(5));
    return 0;
}
"#;

const PROGRAMS: [(&str, &str); 3] = [
    ("syscalls", SYSCALLS),
    ("clobbers", CLOBBERS),
    ("variables", VARIABLES),
];

#[test]
fn named_registers_run_as_gcc_14_runs_them() {
    let directory = lane::directory("asm-registers");
    let mut script = String::from(lane::TOOLS);
    for (name, source) in PROGRAMS {
        std::fs::write(directory.join(format!("{name}.c")), source).unwrap();
        for level in ["-O0", "-O2"] {
            lane::compile(&directory, &format!("{name}{level}"), &[level], source);
        }
        script.push_str(&format!(
            "$GCC -O0 -static {name}.c -o {name}.gcc0\n$GCC -O2 -static {name}.c -o {name}.gcc2\n\
             $CLANG -O2 -c {name}.c -o {name}.clang2.o\n$GCC -static {name}.clang2.o -o {name}.clang2\n\
             for b in gcc0 gcc2 clang2; do qemu-riscv64 ./{name}.$b > {name}.$b.out; done\n\
             for l in -O0 -O2; do\n\
               $AS {name}$l.s -o {name}$l.o\n$GCC -static {name}$l.o -o {name}$l\n\
               $CLANG -c {name}$l.s -o {name}$l.llvm.o\n\
               qemu-riscv64 ./{name}$l > {name}$l.out\n\
             done\n"
        ));
    }
    lane::expect_success("RISC-V64", &lane::qemu(&directory, &script), &directory);
    for (name, _) in PROGRAMS {
        let oracle = lane::printed(&directory, &format!("{name}.gcc0.out"));
        assert!(oracle.contains(' '), "{name}: GCC printed {oracle:?}");
        for other in ["gcc2", "clang2"] {
            assert_eq!(
                lane::printed(&directory, &format!("{name}.{other}.out")),
                oracle,
                "{name} {other}"
            );
        }
        for level in ["-O0", "-O2"] {
            assert_eq!(
                lane::printed(&directory, &format!("{name}{level}.out")),
                oracle,
                "{name} {level}; retained {}",
                directory.display()
            );
        }
    }
    std::fs::remove_dir_all(directory).unwrap();
}

/// The register names that GCC 14 accepts in a clobber list, spelled by ABI
/// name and by number, compile; so do the names that are not allocatable
/// (`zero`, `gp`, `tp`, `t0`, `t1`, `t2`, `t3`), which no clobber can change
/// for the allocator, and `ra`.
#[test]
fn every_gcc_14_spelling_of_a_clobber_compiles() {
    let directory = lane::directory("asm-clobbers");
    let names = [
        "zero", "ra", "gp", "tp", "t0", "t1", "t2", "t3", "t4", "t5", "t6", "s1", "s2", "s11",
        "a0", "a1", "a7", "x0", "x1", "x3", "x5", "x9", "x10", "x17", "x18", "x27", "x28", "x31",
        "f0", "f7", "f8", "f10", "f31", "ft0", "ft7", "ft8", "ft11", "fs0", "fs1", "fs2", "fs11",
        "fa0", "fa7", "cc", "memory",
    ];
    for (index, name) in names.iter().enumerate() {
        let source =
            format!("int f(int x) {{ __asm__ volatile(\"nop\" ::: \"{name}\"); return x + 1; }}\n");
        lane::compile(&directory, &format!("clobber{index}"), &["-O0"], &source);
        lane::compile(&directory, &format!("clobber{index}o2"), &["-O2"], &source);
    }
    std::fs::remove_dir_all(directory).unwrap();
}

/// The border of the subset: a code and a reason that names the register.
#[test]
fn a_register_outside_the_subset_is_refused_with_a_code_and_a_reason() {
    let clobber = |name: &str| {
        format!("int f(int x) {{ __asm__ volatile(\"nop\" ::: \"{name}\"); return x; }}\n")
    };
    let binding = |name: &str| {
        format!("long f(long x) {{ register long r __asm__(\"{name}\") = x; __asm__ volatile(\"nop\" : \"+r\"(r)); return r; }}\n")
    };
    let refused: Vec<(String, &str, &str)> = vec![
        (clobber("s0"), "E4009", "frame register"),
        (clobber("x8"), "E4009", "frame register"),
        (clobber("sp"), "E3021", "sp"),
        (clobber("x2"), "E3021", "x2"),
        (clobber("fp"), "E3021", "fp"),
        (clobber("x32"), "E3021", "x32"),
        (clobber("w10"), "E3021", "w10"),
        (clobber("d0"), "E3021", "d0"),
        (clobber("v0"), "E3021", "v0"),
        (clobber("rax"), "E3021", "rax"),
        (clobber("bogus"), "E3021", "bogus"),
        (binding("t0"), "E3021", "t0"),
        (binding("t1"), "E3021", "t1"),
        (binding("t3"), "E3021", "t3"),
        (binding("x7"), "E3021", "t2"),
        (binding("s0"), "E3021", "s0"),
        (binding("gp"), "E3021", "gp"),
        (binding("tp"), "E3021", "tp"),
        (binding("zero"), "E3021", "zero"),
        (binding("sp"), "E3021", "sp"),
        (binding("x31x"), "E3021", "x31x"),
        (
            "long f(long x) { register long r __asm__(\"a0\") = x; __asm__ volatile(\"nop\" : \"+r\"(r) :: \"a0\"); return r; }\n"
                .to_owned(),
            "E3021",
            "clobbered",
        ),
    ];
    for (source, code, reason) in refused {
        let output = lane::evocc(&[lane::TARGET, "--emit=asm", "/dev/stdin"], &source);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{source}: {stderr}");
        assert!(
            stderr.contains(&format!("error[{code}]")),
            "{source}: expected {code}, got {stderr}"
        );
        assert!(
            stderr.contains(reason),
            "{source}: expected the reason {reason:?}, got {stderr}"
        );
    }
}

/// A file-scope register variable is an implicit `asm` that reads and writes
/// its register with `mv` (EvoIR 10.1.18). The base wrote the `mov` of AArch64
/// for it, which no RISC-V64 assembler takes. The text assembles with GNU as
/// and with the LLVM assembler; a register that EvoCC keeps for itself, a
/// floating-point register and an unknown name are refused.
#[test]
fn a_file_scope_register_variable_reads_and_writes_its_register() {
    let directory = lane::directory("asm-global");
    let source = "register long g __asm__(\"s11\");\nlong get(void) { return g; }\nvoid set(long x) { g = x; }\n";
    let mut script = String::from(lane::TOOLS);
    for level in ["-O0", "-O2"] {
        lane::compile(&directory, &format!("global{level}"), &[level], source);
        let text = lane::printed(&directory, &format!("global{level}.s"));
        let moves: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("mv "))
            .collect();
        assert!(
            moves.iter().any(|line| line.ends_with(", s11")),
            "{level}: no read of s11 in {text}"
        );
        assert!(
            moves.iter().any(|line| line.starts_with("mv s11, ")),
            "{level}: no write of s11 in {text}"
        );
        assert!(!text.contains("mov "), "{level}: {text}");
        script.push_str(&format!("$AS global{level}.s -o global{level}.o\n$CLANG -c global{level}.s -o global{level}.llvm.o\n"));
    }
    lane::expect_success("RISC-V64", &lane::qemu(&directory, &script), &directory);
    for (name, reason) in [
        ("t0", "t0"),
        ("sp", "sp"),
        ("fa0", "fa0"),
        ("bogus", "bogus"),
    ] {
        let source =
            format!("register long g __asm__(\"{name}\");\nlong get(void) {{ return g; }}\n");
        let output = lane::evocc(&[lane::TARGET, "--emit=asm", "/dev/stdin"], &source);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{name}: {stderr}");
        assert!(
            stderr.contains("error[E3021]") && stderr.contains(reason),
            "{name}: {stderr}"
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}
