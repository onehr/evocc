//! A `volatile long double` access on RISC-V64 (M6a). GCC 14 accesses the low
//! half first, for a load and for a store, at every optimization level;
//! Clang 19 accesses the high half first. EvoCC follows GCC 14. The values
//! agree with GCC 14 under `qemu-riscv64`; the order is checked in the
//! assembly text and by a store that straddles the end of a mapped page.

mod riscv64_lane;
use riscv64_lane as lane;

/// Loads, stores and copies through a volatile pointer and a volatile global,
/// for `long double` and for `__int128`, with the pointer in the register
/// that the low half of a result takes, and the access twice in one function.
const VALUES: &str = r#"
#include <stdio.h>
#include <string.h>
volatile long double vl = 1.5L;
volatile __int128 vi = 7;
volatile long double varr[3];
static void show(const char *tag, long double x)
{
    unsigned char b[16];
    memcpy(b, &x, 16);
    printf("%s ", tag);
    for (int i = 15; i >= 0; i--) printf("%02x", b[i]);
    printf("\n");
}
static void showi(const char *tag, __int128 x) { printf("%s %016llx%016llx\n", tag, (unsigned long long)(x >> 64), (unsigned long long)x); }
__attribute__((noinline)) long double rd(volatile long double *p) { return *p; }
__attribute__((noinline)) void wr(volatile long double *p, long double x) { *p = x; }
__attribute__((noinline)) void copy(volatile long double *d, volatile long double *s) { *d = *s; }
__attribute__((noinline)) long double twice(volatile long double *p) { return *p + *p; }
__attribute__((noinline)) void incr(volatile long double *p) { *p = *p + 1.0L; }
__attribute__((noinline)) long double rdg(void) { return vl; }
__attribute__((noinline)) void wrg(long double x) { vl = x; }
__attribute__((noinline)) long double elem(long i) { return varr[i]; }
__attribute__((noinline)) void setelem(long i, long double x) { varr[i] = x; }
__attribute__((noinline)) __int128 rdi(volatile __int128 *p) { return *p; }
__attribute__((noinline)) void wri(volatile __int128 *p, __int128 x) { *p = x; }
int main(void)
{
    long double a = 3.25L, b;
    wr(&vl, -2.5L);
    show("rd", rd(&vl));
    copy(&varr[1], &vl);
    show("copy", rd(&varr[1]));
    show("twice", twice(&vl));
    incr(&vl);
    show("incr", rdg());
    wrg(a);
    show("wrg", vl);
    setelem(2, 1.0L / 3.0L);
    show("elem", elem(2));
    b = varr[2] * 3.0L;
    show("times", b);
    wri(&vi, ((__int128)0x0123456789abcdefLL << 64) | 0x0fedcba987654321ULL);
    showi("rdi", rdi(&vi));
    showi("vi", vi);
    return 0;
}
"#;

/// A `long double` whose low half lies at the end of a writable page and whose
/// high half lies on a page that cannot be written. The store writes the low
/// half first, the fault stops it, and the program prints what the low half
/// holds. A load of the same object faults too.
const ORDER: &str = r#"
#include <setjmp.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>
static sigjmp_buf env;
static void handler(int sig) { (void)sig; siglongjmp(env, 1); }
__attribute__((noinline)) void store(volatile long double *p, long double x) { *p = x; }
__attribute__((noinline)) long double load(volatile long double *p) { return *p; }
int main(void)
{
    long page = sysconf(_SC_PAGESIZE);
    unsigned char *base = mmap(0, 2 * page, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    unsigned long long low;
    volatile long double *p = (volatile long double *)(base + page - 8);
    long double v = 1.0L / 3.0L;
    memset(base, 0xaa, 2 * page);
    mprotect(base + page, page, PROT_NONE);
    signal(SIGSEGV, handler);
    if (sigsetjmp(env, 1) == 0) { store(p, v); printf("no fault\n"); }
    else { memcpy(&low, base + page - 8, 8); printf("store faulted, low half %s\n", low == 0xaaaaaaaaaaaaaaaaULL ? "untouched" : "written"); }
    if (sigsetjmp(env, 1) == 0) { (void)load(p); printf("no fault\n"); }
    else printf("load faulted\n");
    return 0;
}
"#;

/// The instructions of `function` in `assembly`: the text between its label
/// and its `.size` line.
fn body<'a>(assembly: &'a str, function: &str) -> &'a str {
    let start = assembly.find(&format!("\n{function}:\n")).unwrap();
    let end = assembly[start..].find(".size").unwrap();
    &assembly[start..start + end]
}

/// The offsets of the accesses of `body` that use `mnemonic` and do not go
/// through the stack or the frame pointer, in order.
fn offsets(body: &str, mnemonic: &str) -> Vec<i64> {
    body.lines()
        .map(str::trim)
        .filter(|line| line.starts_with(&format!("{mnemonic} ")))
        .filter_map(|line| {
            let (_, operand) = line.rsplit_once(',')?;
            let (offset, base) = operand.trim().split_once('(')?;
            (!matches!(base.trim_end_matches(')'), "sp" | "s0")).then_some(())?;
            offset.trim().parse::<i64>().ok()
        })
        .collect()
}

#[test]
fn a_volatile_quad_access_reads_and_writes_the_low_half_first() {
    let directory = lane::directory("volatile");
    for (name, source) in [("values", VALUES), ("order", ORDER)] {
        std::fs::write(directory.join(format!("{name}.c")), source).unwrap();
        for level in ["-O0", "-O2"] {
            lane::compile(&directory, &format!("{name}{level}"), &[level], source);
        }
    }
    for level in ["-O0", "-O2"] {
        let assembly = std::fs::read_to_string(directory.join(format!("values{level}.s"))).unwrap();
        for (function, mnemonic) in [("rd", "ld"), ("rdg", "ld"), ("wr", "sd"), ("wrg", "sd")] {
            let accesses = offsets(body(&assembly, function), mnemonic);
            let wanted = accesses.iter().position(|offset| *offset == 0);
            let high = accesses.iter().position(|offset| *offset == 8);
            // The global is reached through its address, so its halves are the
            // accesses at 0 and 8 from that address.
            assert!(
                wanted.zip(high).is_some_and(|(low, high)| low < high),
                "{function} {level}: the low half must come first, offsets {accesses:?}"
            );
        }
    }
    let mut script = String::from(lane::TOOLS);
    for name in ["values", "order"] {
        script.push_str(&format!(
            "$GCC -O0 -static {name}.c -o {name}.gcc0\n$GCC -O2 -static {name}.c -o {name}.gcc2\n\
             $CLANG -O2 -c {name}.c -o {name}.clang2.o\n$GCC -static {name}.clang2.o -o {name}.clang2\n\
             qemu-riscv64 ./{name}.gcc0 > {name}.gcc0.out\nqemu-riscv64 ./{name}.gcc2 > {name}.gcc2.out\n\
             qemu-riscv64 ./{name}.clang2 > {name}.clang2.out\n\
             for l in -O0 -O2; do\n\
               $AS {name}$l.s -o {name}$l.o\n$GCC -static {name}$l.o -o {name}$l\n\
               $CLANG -c {name}$l.s -o {name}$l.llvm.o\n\
               qemu-riscv64 ./{name}$l > {name}$l.out\n\
             done\n"
        ));
    }
    lane::expect_success("RISC-V64", &lane::qemu(&directory, &script), &directory);
    let oracle = lane::printed(&directory, "values.gcc0.out");
    assert!(
        oracle.contains("rd c0004000000000000000000000000000\n"),
        "{oracle}"
    );
    assert!(
        oracle.contains("rdi 0123456789abcdef0fedcba987654321\n"),
        "{oracle}"
    );
    assert_eq!(lane::printed(&directory, "values.gcc2.out"), oracle);
    assert_eq!(lane::printed(&directory, "values.clang2.out"), oracle);
    // GCC 14 stores the low half first; Clang 19 stores the high half first,
    // so its store stops at the fault with the low half untouched.
    let order = lane::printed(&directory, "order.gcc0.out");
    assert_eq!(order, "store faulted, low half written\nload faulted\n");
    assert_eq!(lane::printed(&directory, "order.gcc2.out"), order);
    assert_eq!(
        lane::printed(&directory, "order.clang2.out"),
        "store faulted, low half untouched\nload faulted\n"
    );
    for level in ["-O0", "-O2"] {
        for name in ["values", "order"] {
            let expected = lane::printed(&directory, &format!("{name}.gcc0.out"));
            assert_eq!(
                lane::printed(&directory, &format!("{name}{level}.out")),
                expected,
                "{name} {level}; retained {}",
                directory.display()
            );
        }
    }
    std::fs::remove_dir_all(directory).unwrap();
}
