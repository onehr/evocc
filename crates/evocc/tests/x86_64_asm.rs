//! Inline assembly with operands on x86-64 (M5b). Each program is built by
//! EvoCC at `-O0` and `-O2` and by GCC 14 at `-O0`, and runs under Rosetta
//! and under `qemu-x86_64 -cpu qemu64`. GCC 14 is the oracle: every build
//! prints the same bytes. The refusals at the border of the subset have a
//! code and a reason each.

mod x86_64_lane;
use x86_64_lane::{amd64, compile, directory, evocc, expect_success, printed, qemu, TARGET};

/// One test of each constraint letter of the subset. A fixed letter binds an
/// input or an output to one register, and the template reads or writes that
/// register by name.
const LETTERS: &str = r#"
#include <stdio.h>
#define IN(L, REG) static unsigned in_##L(unsigned v) { unsigned o; __asm__ volatile("movl %%" REG ", %0" : "=r"(o) : #L(v)); return o; }
#define OUT(L, REG) static unsigned out_##L(unsigned v) { unsigned o; __asm__ volatile("movl %1, %%" REG : "=" #L(o) : "r"(v)); return o; }
IN(a, "eax") IN(b, "ebx") IN(c, "ecx") IN(d, "edx") IN(S, "esi") IN(D, "edi")
OUT(a, "eax") OUT(b, "ebx") OUT(c, "ecx") OUT(d, "edx") OUT(S, "esi") OUT(D, "edi")
static unsigned long r_(unsigned long v) { unsigned long o; __asm__("movq %1, %0" : "=r"(o) : "r"(v)); return o; }
static unsigned char q_(unsigned a, unsigned b) { unsigned char r; __asm__("cmpl %2, %1; setb %0" : "=q"(r) : "r"(a), "r"(b) : "cc"); return r; }
static int q_use(unsigned a, unsigned b) { unsigned char r = q_(a, b); return r == 1 ? 100 : r == 0 ? 200 : 300; }
static unsigned i_(unsigned a) { unsigned r; __asm__("movl %1, %0; addl %2, %0" : "=r"(r) : "r"(a), "i"(1000)); return r; }
static unsigned n_(unsigned a) { unsigned r; __asm__("movl %1, %0; subl %2, %0" : "=r"(r) : "r"(a), "n"(7)); return r; }
static unsigned m_(unsigned *p) { unsigned r; __asm__("movl %1, %0" : "=r"(r) : "m"(*p)); return r; }
static void m_out(unsigned *p, unsigned v) { __asm__ volatile("movl %1, %0" : "=m"(*p) : "r"(v)); }
static unsigned g_in(unsigned a) { unsigned r; __asm__("movl %1, %0" : "=r"(r) : "g"(a)); return r; }
static unsigned g_imm(void) { unsigned r; __asm__("movl %1, %0" : "=r"(r) : "g"(77)); return r; }
static unsigned g_out(unsigned a) { unsigned r; __asm__("movl %1, %0" : "=g"(r) : "r"(a)); return r; }
static double x_sqrt(double v) { double r; __asm__("sqrtsd %1, %0" : "=x"(r) : "x"(v)); return r; }
static float x_add(float a, float b) { __asm__("addss %1, %0" : "+x"(a) : "x"(b)); return a; }
int main(void)
{
    unsigned cell = 5;
    printf("in %u %u %u %u %u %u\n", in_a(1), in_b(2), in_c(3), in_d(4), in_S(5), in_D(6));
    printf("out %u %u %u %u %u %u\n", out_a(11), out_b(12), out_c(13), out_d(14), out_S(15), out_D(16));
    printf("r %lu q %d %d %d %d i %u n %u\n", r_(123456789012UL), q_(1, 2), q_(2, 1), q_use(1, 2), q_use(2, 1), i_(5), n_(50));
    m_out(&cell, 99);
    printf("m %u %u g %u %u %u\n", m_(&cell), cell, g_in(31), g_imm(), g_out(32));
    printf("x %g %g\n", x_sqrt(2.25), x_add(1.5f, 2.25f));
    return 0;
}
"#;

/// The alternatives of one string, the ties, the read-write and early-clobber
/// markers, and each width modifier.
const ALTERNATIVES: &str = r#"
#include <stdio.h>
static unsigned rm_(unsigned a, unsigned *p) { unsigned r; __asm__("addl %1, %0" : "=r"(r) : "rm"(*p), "0"(a)); return r; }
static unsigned mr_(unsigned a, unsigned *p) { unsigned r; __asm__("addl %1, %0" : "=r"(r) : "mr"(*p), "0"(a)); return r; }
static unsigned ri_const(unsigned a) { unsigned r; __asm__("addl %1, %0" : "=r"(r) : "ri"(5), "0"(a)); return r; }
static unsigned ri_var(unsigned a, unsigned b) { unsigned r; __asm__("addl %1, %0" : "=r"(r) : "ri"(b), "0"(a)); return r; }
static unsigned ir_const(unsigned a) { unsigned r; __asm__("addl %1, %0" : "=r"(r) : "ir"(6), "0"(a)); return r; }
static unsigned rmi_(unsigned a, unsigned *p) { unsigned r; __asm__("addl %1, %0" : "=r"(r) : "rmi"(*p), "0"(a)); return r; }
static unsigned rmi_const(unsigned a) { unsigned r; __asm__("addl %1, %0" : "=r"(r) : "rmi"(8), "0"(a)); return r; }
static unsigned out_rm(unsigned a) { unsigned r; __asm__("movl %1, %0" : "=rm"(r) : "r"(a)); return r; }
static unsigned tie(unsigned a) { unsigned r; __asm__("addl $7, %0" : "=r"(r) : "0"(a)); return r; }
static unsigned rw(unsigned a) { __asm__("negl %0" : "+r"(a)); return a; }
static unsigned early(unsigned in) { unsigned out; __asm__("movl $1, %0; addl %1, %0" : "=&r"(out) : "r"(in)); return out; }
static unsigned early_rw(unsigned in, unsigned add) { unsigned out = in; __asm__("movl $2, %1; addl %2, %0" : "+&r"(out), "=&r"(add) : "r"(in)); return out + add; }
static unsigned mod_b(unsigned v) { unsigned r; __asm__("movzbl %b1, %0" : "=r"(r) : "r"(v)); return r; }
static unsigned mod_h(unsigned v) { unsigned r; __asm__("movzbl %h1, %0" : "=r"(r) : "c"(v)); return r; }
static unsigned mod_w(unsigned v) { unsigned r; __asm__("movzwl %w1, %0" : "=r"(r) : "r"(v)); return r; }
static unsigned long mod_k(unsigned long v) { unsigned long r; __asm__("movl %k1, %k0" : "=r"(r) : "r"(v)); return r; }
static unsigned mod_q(void) { unsigned r; __asm__("movq $-1, %q0" : "=r"(r)); return r; }
static unsigned mod_c(unsigned a) { unsigned r; __asm__("leal %c2(%1), %0" : "=r"(r) : "r"(a), "i"(300)); return r; }
static unsigned byte_view(unsigned char c) { unsigned char r; __asm__("movb %1, %0; incb %0" : "=q"(r) : "q"(c)); return r; }
int main(void)
{
    unsigned cell = 40;
    printf("rm %u %u %u\n", rm_(2, &cell), mr_(3, &cell), out_rm(9));
    printf("ri %u %u %u %u\n", ri_const(1), ri_var(1, 20), ir_const(1), rmi_(4, &cell));
    printf("rmi %u tie %u rw %u early %u %u\n", rmi_const(1), tie(10), rw(5), early(40), early_rw(10, 3));
    printf("mods %u %u %u %lu %u %u %u\n", mod_b(0x1234), mod_h(0x1234), mod_w(0x12345678), mod_k(0x123456789abcUL),
           mod_q(), mod_c(5), byte_view(41));
    return 0;
}
"#;

/// The programs of the goal: the time stamp counter, `cpuid`, a byte swap, an
/// exchange, a compare-exchange, an exchange-and-add, a multiply with two
/// fixed outputs and a block copy with three fixed registers.
const INSTRUCTIONS: &str = r#"
#include <stdio.h>
typedef unsigned long long u64;
static u64 tsc(void) { unsigned lo, hi; __asm__ volatile("rdtsc" : "=a"(lo), "=d"(hi)); return ((u64)hi << 32) | lo; }
static void cpu(unsigned leaf, unsigned sub, unsigned *o)
{
    unsigned a, b, c, d;
    __asm__ volatile("cpuid" : "=a"(a), "=b"(b), "=c"(c), "=d"(d) : "0"(leaf), "2"(sub));
    o[0] = a; o[1] = b; o[2] = c; o[3] = d;
}
static unsigned bswap32(unsigned x) { __asm__("bswap %0" : "+r"(x)); return x; }
static unsigned long bswap64(unsigned long x) { __asm__("bswap %0" : "+r"(x)); return x; }
static unsigned xchg(unsigned *p, unsigned v) { __asm__ volatile("xchgl %0, %1" : "+r"(v), "+m"(*p) :: "memory"); return v; }
static unsigned cas(unsigned *p, unsigned old, unsigned nw)
{
    unsigned prev;
    __asm__ volatile("lock; cmpxchgl %2, %1" : "=a"(prev), "+m"(*p) : "r"(nw), "0"(old) : "memory", "cc");
    return prev;
}
static unsigned xadd(unsigned *p, unsigned v) { __asm__ volatile("lock; xaddl %0, %1" : "+r"(v), "+m"(*p) :: "memory", "cc"); return v; }
static void mul(unsigned long a, unsigned long b, unsigned long *o)
{
    unsigned long lo, hi;
    __asm__("mulq %3" : "=a"(lo), "=d"(hi) : "0"(a), "rm"(b) : "cc");
    o[0] = lo; o[1] = hi;
}
static void copy(char *d, const char *s, unsigned long n) { __asm__ volatile("rep movsb" : "+D"(d), "+S"(s), "+c"(n) :: "memory"); }
int main(void)
{
    unsigned id[4], id1[4], cell = 7, first, second, third, fourth;
    u64 a = tsc(), b = tsc();
    char out[16] = "..............", in[] = "copied";
    unsigned long m[2];
    cpu(0, 0, id);
    cpu(1, 0, id1);
    printf("rdtsc %d\n", b >= a);
    printf("cpuid %.4s%.4s%.4s max>=1 %d family %u\n", (char *)&id[1], (char *)&id[3], (char *)&id[2], id[0] >= 1, (id1[0] >> 8) & 15);
    printf("bswap %08x %016lx\n", bswap32(0x11223344), bswap64(0x1122334455667788UL));
    first = xchg(&cell, 9);
    printf("xchg %u %u\n", first, cell);
    first = cas(&cell, 9, 10);
    second = cell;
    third = cas(&cell, 1, 2);
    fourth = cell;
    printf("cas %u %u %u %u\n", first, second, third, fourth);
    first = xadd(&cell, 5);
    printf("xadd %u %u\n", first, cell);
    mul(0xfedcba9876543210UL, 0x0123456789abcdefUL, m);
    copy(out, in, sizeof in);
    printf("mul %016lx %016lx copy %s\n", m[0], m[1], out);
    return 0;
}
"#;

/// The immediate with `%c`, a `memory` clobber that orders a store, and the
/// clobbers: a callee-saved register, a caller-saved one, a vector register
/// and the flags.
const CLOBBERS: &str = r#"
#include <stdio.h>
static int cell;
static int read_cell(void) { int r; __asm__ volatile("movl %1, %0" : "=r"(r) : "m"(cell) : "memory"); return r; }
__attribute__((noinline)) static int ordered(void)
{
    cell = 5;
    __asm__ volatile("" ::: "memory");
    int seen = read_cell();
    cell = 6;
    __asm__ volatile("" ::: "memory");
    return seen * 10 + read_cell();
}
__attribute__((noinline)) static void smash(void) { __asm__ volatile("movl $0x12345678, %%ebx; xorl %%ecx, %%ecx" ::: "rbx", "rcx", "cc"); }
__attribute__((noinline)) static void smash_vector(void) { __asm__ volatile("pxor %%xmm3, %%xmm3" ::: "xmm3", "memory"); }
static void immediate(void) { __asm__ volatile(".byte %c0" :: "i"(0x90)); }
int main(int argc, char **argv)
{
    long keep = argc * 1000 + 7;
    double dkeep = argc + 0.25;
    (void)argv;
    smash();
    smash_vector();
    immediate();
    printf("order %d keep %ld dkeep %g\n", ordered(), keep, dkeep);
    return 0;
}
"#;

/// The idioms of system code: a system call with fixed registers and a
/// clobber of a reserved register, string instructions with three fixed
/// registers, operands that are members of a record and of an array, and a
/// `cpuid` while many values are live.
const IDIOMS: &str = r#"
#include <stdio.h>
static inline long sys3(long n, long a1, long a2, long a3)
{
    long ret;
    __asm__ volatile("syscall" : "=a"(ret) : "0"(n), "D"(a1), "S"(a2), "d"(a3) : "rcx", "r11", "memory", "cc");
    return ret;
}
static inline void cpu_relax(void) { __asm__ volatile("pause" ::: "memory"); }
static inline unsigned long read_fs(void) { unsigned long v; __asm__ volatile("movq %%fs:0, %0" : "=r"(v)); return v; }
static inline void full_barrier(void) { __asm__ volatile("lock; addl $0,0(%%rsp)" ::: "memory", "cc"); }
static inline void *memset_rep(void *d, int c, unsigned long n) { void *r = d; __asm__ volatile("rep stosb" : "+D"(d), "+c"(n) : "a"(c) : "memory"); return r; }
static inline unsigned long strlen_scas(const char *s)
{
    const char *p = s; unsigned long n = ~0UL;
    __asm__ volatile("repne scasb" : "+D"(p), "+c"(n) : "a"(0) : "cc", "memory");
    return ~n - 1;
}
static inline int bsf(unsigned long x) { long r; __asm__("bsfq %1, %0" : "=r"(r) : "rm"(x) : "cc"); return (int)r; }
struct s { int a; long b; char c[8]; };
static long fields(struct s *p, long *arr)
{
    long t;
    __asm__ volatile("movq %3, %0; addq %4, %0; addl $1, %1; incb %2" : "=&r"(t), "+m"(p->a), "+m"(p->c[2]) : "m"(p->b), "m"(arr[3]) : "cc");
    return t;
}
__attribute__((noinline)) static long pressure(long a, long b, long c, long d, long e, long f, long g, long h)
{
    unsigned lo, hi, ebx, ecx;
    long x1 = a * 3, x2 = b * 5, x3 = c * 7, x4 = d * 11, x5 = e * 13, x6 = f * 17;
    __asm__ volatile("cpuid" : "=a"(lo), "=b"(ebx), "=c"(ecx), "=d"(hi) : "0"(0), "2"(0));
    return x1 + x2 + x3 + x4 + x5 + x6 + g + h + (lo >= 1) + (ebx != 0);
}
__attribute__((noinline)) static unsigned many(unsigned a, unsigned b, unsigned c, unsigned d, unsigned e, unsigned f)
{
    unsigned r1, r2, r3;
    __asm__("leal (%3,%4), %0; leal (%5,%6), %1; xorl %1, %0; movl %0, %2" : "=&r"(r1), "=&r"(r2), "=r"(r3) : "r"(a), "r"(b), "r"(c), "r"(d) : "cc");
    return r1 + r2 + r3 + e + f;
}
int main(void)
{
    static const char msg[] = "hello from syscall\n";
    char buf[32];
    struct s st = {1, 100, "abcdefg"};
    long arr[5] = {0, 1, 2, 10, 4};
    long written = sys3(1, 1, (long)msg, sizeof msg - 1);
    cpu_relax();
    full_barrier();
    memset_rep(buf, 'x', 31);
    buf[31] = 0;
    buf[9] = 0;
    long t = fields(&st, arr);
    printf("%ld %d\n", written, read_fs() != 0);
    printf("%lu %d %d %ld %d %d %c\n", strlen_scas(buf), bsf(0x400), bsf(1UL << 40), t, st.a, st.c[2], st.c[2]);
    printf("%ld %u\n", pressure(1, 2, 3, 4, 5, 6, 7, 8), many(1, 2, 3, 4, 5, 6));
    return 0;
}
"#;

const PROGRAMS: &[(&str, &str)] = &[
    ("letters", LETTERS),
    ("alternatives", ALTERNATIVES),
    ("instructions", INSTRUCTIONS),
    ("clobbers", CLOBBERS),
    ("idioms", IDIOMS),
];

#[test]
fn every_letter_alternative_modifier_and_clobber_runs_as_gcc_14_runs_it() {
    let directory = directory("asm");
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

/// Each form at the border of the subset is refused with a code and a reason
/// that names it. The source of each is otherwise valid.
#[test]
fn a_form_outside_the_subset_is_refused_with_a_code_and_a_reason() {
    let refused: &[(&str, &str, &str, &str)] = &[
        (
            "asm goto",
            "int f(void) { __asm__ goto(\"jmp %l0\" :::: out); return 1; out: return 2; }",
            "E4009",
            "asm goto",
        ),
        (
            "flag output",
            "int f(int a) { int z; __asm__(\"cmpl $0, %1\" : \"=@ccz\"(z) : \"r\"(a)); return z; }",
            "E3021",
            "flag output",
        ),
        (
            "x87 constraint",
            "double f(double a) { double r; __asm__(\"fsqrt\" : \"=t\"(r) : \"0\"(a)); return r; }",
            "E3021",
            "x87",
        ),
        (
            "vector operand",
            "typedef int v4 __attribute__((vector_size(16)));\nv4 f(v4 a) { __asm__(\"\" : \"+x\"(a)); return a; }",
            "E3021",
            "vector",
        ),
        (
            "unknown letter",
            "int f(int a) { int r; __asm__(\"movl %1, %0\" : \"=r\"(r) : \"I\"(5)); return r + a; }",
            "E3021",
            "constraint 'I'",
        ),
        (
            "unknown modifier",
            "int f(int a) { int r; __asm__(\"movl %z1, %0\" : \"=r\"(r) : \"r\"(a)); return r; }",
            "E3021",
            "modifier 'z'",
        ),
        (
            "frame register clobber",
            "void f(void) { __asm__ volatile(\"\" ::: \"rbp\"); }",
            "E4009",
            "frame register",
        ),
        (
            "stack register clobber",
            "void f(void) { __asm__ volatile(\"\" ::: \"rsp\"); }",
            "E3021",
            "clobber",
        ),
        (
            "x87 register clobber",
            "void f(void) { __asm__ volatile(\"\" ::: \"st\"); }",
            "E3021",
            "clobber",
        ),
    ];
    for (name, source, code, reason) in refused {
        let output = evocc(&[TARGET, "--emit=asm", "/dev/stdin"], source);
        let text = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{name}: {text}");
        assert!(text.contains(&format!("error[{code}]")), "{name}: {text}");
        assert!(text.contains(reason), "{name}: {reason}: {text}");
    }
}
