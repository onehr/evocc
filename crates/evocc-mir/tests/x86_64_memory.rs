use std::fmt::Write as _;
use std::process::Command;

use evocc_memory::CopyVolatility;
use evocc_mir::*;

fn copy(name: &str, size: u64, align: u32, volatile: CopyVolatility) -> Allocated {
    let r = |id| VReg::new(id, RegClass::Gpr64);
    let function = MFunction {
        name: name.into(),
        blocks: vec![MBlock {
            id: 0,
            args: vec![r(0), r(1), r(2)],
            insts: vec![MInst::MemCopy {
                dst: r(0),
                src: r(1),
                size,
                align,
                volatile,
            }],
            term: MTerm::Ret { values: vec![r(2)] },
        }],
    };
    validate_module(&MModule {
        globals: vec![],
        functions: vec![function.clone()],
    })
    .unwrap();
    let linear = regalloc::checked_out_of_ssa(&function, true).unwrap();
    let allocated = allocate_for(Target::LinuxX86_64, &linear).unwrap();
    verify_allocation_against(Target::LinuxX86_64, &linear, &allocated).unwrap();
    allocated
}

#[test]
fn copies_preserve_bytes_bounds_and_live_arguments() {
    let mut cases = Vec::new();
    for size in (0..=80).chain([127, 128, 129, 256]) {
        for align in [1, 2, 4, 8, 16, 64] {
            cases.push((size, align, CopyVolatility::None));
        }
    }
    for mode in [
        CopyVolatility::Read,
        CopyVolatility::Write,
        CopyVolatility::ReadWrite,
    ] {
        for size in [1, 2, 4, 8] {
            for align in [size, 16] {
                cases.push((size, align as u32, mode));
            }
        }
    }
    let mut assembly = String::new();
    let mut declarations = String::new();
    let mut checks = String::new();
    for (index, (size, align, mode)) in cases.iter().copied().enumerate() {
        let name = format!("copy_{index}");
        let function = copy(&name, size, align, mode);
        let emitted = isa::x86_64::emit::emit_function(&function).unwrap();
        if mode != CopyVolatility::None {
            let suffix = match size {
                1 => "b",
                2 => "w",
                4 => "l",
                8 => "q",
                _ => unreachable!(),
            };
            assert_eq!(
                emitted
                    .lines()
                    .filter(|l| l.contains(&format!("mov{suffix} 0(")))
                    .count(),
                1,
                "{emitted}"
            );
            assert_eq!(
                emitted
                    .lines()
                    .filter(|l| l.contains(&format!("mov{suffix} %r10")) && l.contains(", 0("))
                    .count(),
                1,
                "{emitted}"
            );
        }
        assert_eq!(emitted.contains("rep movsb"), size > 64);
        assembly.push_str(&emitted);
        writeln!(
            declarations,
            "extern unsigned long {name}(void *, const void *, unsigned long);"
        )
        .unwrap();
        writeln!(checks, "check({name}, {size}, {align});").unwrap();
    }
    assembly.push_str(".section .note.GNU-stack,\"\",@progbits\n");
    let directory = std::env::temp_dir().join(format!("evocc-x86-copy-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(directory.join("subject.s"), assembly).unwrap();
    let driver = format!(
        r#"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>
{declarations}
typedef unsigned long (*copy_fn)(void *, const void *, unsigned long);
static void check(copy_fn fn, size_t size, size_t align) {{
    _Alignas(64) unsigned char src[384], dst[384], expected[384];
    for (unsigned seed = 0; seed < 6; ++seed) {{
        for (unsigned i = 0; i < sizeof src; ++i) src[i] = (i * 113 + seed * 37) & 255;
        memset(dst, 0xa5, sizeof dst);
        memcpy(expected, dst, sizeof dst);
        memcpy(expected + 64, src + 64, size);
        unsigned long marker = 0xfedcba9876543210UL ^ seed;
        if (fn(dst + 64, src + 64, marker) != marker ||
            memcmp(dst, expected, sizeof dst)) abort();
        if (fn(dst + 64, dst + 64, marker) != marker ||
            memcmp(dst, expected, sizeof dst)) abort();
        for (unsigned i = 0; i < sizeof src; ++i)
            if (src[i] != ((i * 113 + seed * 37) & 255)) abort();
    }}
    if (size % align == 0) {{
        size_t page = sysconf(_SC_PAGESIZE);
        unsigned char *src = mmap(0, 2 * page, PROT_READ | PROT_WRITE,
                                  MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        unsigned char *dst = mmap(0, 2 * page, PROT_READ | PROT_WRITE,
                                  MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        if (src == MAP_FAILED || dst == MAP_FAILED) abort();
        if (mprotect(src + page, page, PROT_NONE) ||
            mprotect(dst + page, page, PROT_NONE)) abort();
        memset(src, 0x5a, page);
        memset(dst, 0xa5, page);
        if (fn(dst + page - size, src + page - size, 123) != 123) abort();
        for (size_t i = 0; i < page; ++i)
            if (src[i] != 0x5a || dst[i] != (i < page - size ? 0xa5 : 0x5a)) abort();
        if (munmap(src, 2 * page) || munmap(dst, 2 * page)) abort();
    }}
}}
int main(void) {{ {checks} puts("copies agree"); return 0; }}
"#
    );
    std::fs::write(directory.join("driver.c"), driver).unwrap();
    let llvm = Command::new("clang")
        .args(["-target", "x86_64-unknown-linux-gnu", "-c"])
        .arg(directory.join("subject.s"))
        .arg("-o")
        .arg(directory.join("llvm.o"))
        .output()
        .unwrap();
    assert!(
        llvm.status.success(),
        "{llvm:?}; retained {}",
        directory.display()
    );
    let output = Command::new("/usr/local/bin/container")
        .args(["run", "--rm", "--platform", "linux/amd64", "--network", "none", "--cpus", "2", "--memory", "2G", "-v"])
        .arg(format!("{}:/work", directory.display()))
        .args(["-w", "/work", "evo-nexlab-amd64:sealed", "sh", "-ec",
            "gcc-14 -c subject.s -o gnu.o; for object in gnu.o llvm.o; do gcc-14 driver.c $object -o probe; ./probe; done"])
        .output().unwrap();
    assert!(
        output.status.success(),
        "{output:?}; retained {}",
        directory.display()
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout)
            .matches("copies agree")
            .count(),
        2
    );
    println!(
        "{} copy shapes; GNU and LLVM runtime results agree",
        cases.len()
    );
    std::fs::remove_dir_all(directory).unwrap();
}

// ---------------------------------------------------------------------------
// Atomics (design Section 3.9)
// ---------------------------------------------------------------------------

use evocc_memory::{AtomicOrder, AtomicRmwOp};

fn pipeline(function: &MFunction) -> Allocated {
    validate_module(&MModule {
        globals: vec![],
        functions: vec![function.clone()],
    })
    .unwrap();
    let linear = regalloc::checked_out_of_ssa(function, true).unwrap();
    let allocated = allocate_for(Target::LinuxX86_64, &linear).unwrap();
    verify_allocation_against(Target::LinuxX86_64, &linear, &allocated).unwrap();
    allocated
}

fn class_of(kind: LoadKind) -> RegClass {
    if matches!(kind, LoadKind::X) {
        RegClass::Gpr64
    } else {
        RegClass::Gpr32
    }
}

/// `unsigned long f(void *base, unsigned long value, unsigned long expected)`
/// with one read-modify-write and its old value as the result.
fn read_modify_write(
    name: &str,
    operation: AtomicRmwOp,
    kind: LoadKind,
    order: AtomicOrder,
) -> Allocated {
    let class = class_of(kind);
    let (base, value, expected, old) = (
        VReg::new(0, RegClass::Gpr64),
        VReg::new(1, class),
        VReg::new(2, class),
        VReg::new(3, class),
    );
    pipeline(&MFunction {
        name: name.into(),
        blocks: vec![MBlock {
            id: 0,
            args: vec![base, value, expected],
            insts: vec![MInst::AtomicRmw {
                dst: old,
                base,
                value,
                expected: (operation == AtomicRmwOp::CompareExchange).then_some(expected),
                operation,
                kind,
                order,
                volatile: false,
            }],
            term: MTerm::Ret { values: vec![old] },
        }],
    })
}

/// `unsigned long load(void *base)` and `void store(void *base, unsigned long value)`.
fn atomic_access(name: &str, load: bool, kind: LoadKind, order: AtomicOrder) -> Allocated {
    let class = class_of(kind);
    let (base, value) = (VReg::new(0, RegClass::Gpr64), VReg::new(1, class));
    let (args, result) = if load {
        (vec![base], vec![value])
    } else {
        (vec![base, value], vec![])
    };
    let function = MFunction {
        name: name.into(),
        blocks: vec![MBlock {
            id: 0,
            args,
            insts: vec![MInst::Atomic {
                load,
                value,
                base,
                kind,
                order,
                volatile: false,
            }],
            term: MTerm::Ret { values: result },
        }],
    };
    pipeline(&function)
}

const WIDTHS: [(LoadKind, u32); 4] = [
    (LoadKind::B, 1),
    (LoadKind::H, 2),
    (LoadKind::W, 4),
    (LoadKind::X, 8),
];

const OPERATIONS: [(AtomicRmwOp, &str); 8] = [
    (AtomicRmwOp::Add, "add"),
    (AtomicRmwOp::Sub, "sub"),
    (AtomicRmwOp::And, "and"),
    (AtomicRmwOp::Or, "or"),
    (AtomicRmwOp::Xor, "xor"),
    (AtomicRmwOp::Nand, "nand"),
    (AtomicRmwOp::Exchange, "xchg"),
    (AtomicRmwOp::CompareExchange, "cas"),
];

const ORDERS: [(AtomicOrder, &str); 4] = [
    (AtomicOrder::Relaxed, "relaxed"),
    (AtomicOrder::Acquire, "acquire"),
    (AtomicOrder::Release, "release"),
    (AtomicOrder::SeqCst, "seq_cst"),
];

/// The driver compares each EvoCC sequence with GCC's own `__atomic` builtin on a twin
/// buffer: the old value that is returned, and every byte around the access.
const ATOMIC_DRIVER: &str = r#"
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef unsigned long (*rmw_fn)(void *, unsigned long, unsigned long);
typedef unsigned long (*load_fn)(void *);
typedef void (*store_fn)(void *, unsigned long);
static const unsigned long samples[] = {0, 1, 2, 0x7f, 0x80, 0xff, 0x7fff, 0x8000, 0xffff,
    0x7fffffff, 0x80000000UL, 0xffffffffUL, 0x123456789abcdef0UL, 0x7fffffffffffffffUL,
    0x8000000000000000UL, ~0UL};
#define COUNT (sizeof samples / sizeof samples[0])
/* Bits above the width of the access that the sequence must ignore. */
#define PAD(BYTES) ((BYTES) == 1 ? 0xabcdef00UL : (BYTES) == 2 ? 0xabcd0000UL : (BYTES) == 4 ? 0xabcd000000000000UL : 0UL)
static void twin(unsigned char *a, unsigned char *b, unsigned long init, unsigned bytes) {
    memset(a, 0xa5, 32);
    memcpy(a + 8, &init, bytes);
    memcpy(b, a, 32);
}
#define RMW_CHECK(T, BYTES, NAME, EXPR) \
    static void check_##NAME##_##BYTES(rmw_fn fn, const char *label) { \
        for (unsigned i = 0; i < COUNT; ++i) \
            for (unsigned j = 0; j < COUNT; ++j) { \
                unsigned char a[32] __attribute__((aligned(16))), b[32] __attribute__((aligned(16))); \
                twin(a, b, samples[i], BYTES); \
                T value = (T)samples[j]; \
                T *p = (T *)(b + 8); \
                T old = EXPR; \
                unsigned long got = fn(a + 8, (unsigned long)value | PAD(BYTES), 0); \
                if (got != (unsigned long)old || memcmp(a, b, 32)) { \
                    printf("FAIL %s %lx %lx got %lx want %lx\n", label, samples[i], samples[j], got, \
                           (unsigned long)old); \
                    exit(1); \
                } \
            } \
    }
#define ALL_WIDTHS(NAME, B) \
    RMW_CHECK(uint8_t, 1, NAME, B(p, value, __ATOMIC_SEQ_CST)) \
    RMW_CHECK(uint16_t, 2, NAME, B(p, value, __ATOMIC_SEQ_CST)) \
    RMW_CHECK(uint32_t, 4, NAME, B(p, value, __ATOMIC_SEQ_CST)) \
    RMW_CHECK(uint64_t, 8, NAME, B(p, value, __ATOMIC_SEQ_CST))
ALL_WIDTHS(add, __atomic_fetch_add)
ALL_WIDTHS(sub, __atomic_fetch_sub)
ALL_WIDTHS(and, __atomic_fetch_and)
ALL_WIDTHS(or, __atomic_fetch_or)
ALL_WIDTHS(xor, __atomic_fetch_xor)
ALL_WIDTHS(nand, __atomic_fetch_nand)
ALL_WIDTHS(xchg, __atomic_exchange_n)
#define CAS_CHECK(T, BYTES) \
    static void check_cas_##BYTES(rmw_fn fn, const char *label) { \
        for (unsigned i = 0; i < COUNT; ++i) \
            for (unsigned j = 0; j < COUNT; ++j) \
                for (unsigned k = 0; k < 2; ++k) { \
                    unsigned char a[32] __attribute__((aligned(16))), b[32] __attribute__((aligned(16))); \
                    twin(a, b, samples[i], BYTES); \
                    T value = (T)samples[j]; \
                    T expected = k ? (T)samples[i] : (T)(samples[i] + 1); \
                    T e = expected; \
                    __atomic_compare_exchange_n((T *)(b + 8), &e, value, 0, __ATOMIC_SEQ_CST, \
                                                __ATOMIC_SEQ_CST); \
                    unsigned long got = fn(a + 8, (unsigned long)value | PAD(BYTES), (unsigned long)expected | PAD(BYTES)); \
                    if (got != (unsigned long)e || memcmp(a, b, 32)) { \
                        printf("FAIL %s %lx %lx %u got %lx want %lx\n", label, samples[i], samples[j], \
                               k, got, (unsigned long)e); \
                        exit(1); \
                    } \
                } \
    }
CAS_CHECK(uint8_t, 1) CAS_CHECK(uint16_t, 2) CAS_CHECK(uint32_t, 4) CAS_CHECK(uint64_t, 8)
#define ACCESS_CHECK(T, BYTES) \
    static void check_load_##BYTES(load_fn fn, const char *label) { \
        for (unsigned i = 0; i < COUNT; ++i) { \
            unsigned char a[32] __attribute__((aligned(16))); \
            T value = (T)samples[i]; \
            memset(a, 0xa5, 32); \
            memcpy(a + 8, &value, BYTES); \
            if (fn(a + 8) != (unsigned long)value) { printf("FAIL %s %lx\n", label, samples[i]); exit(1); } \
        } \
    } \
    static void check_store_##BYTES(store_fn fn, const char *label) { \
        for (unsigned i = 0; i < COUNT; ++i) { \
            unsigned char a[32] __attribute__((aligned(16))), b[32] __attribute__((aligned(16))); \
            memset(a, 0xa5, 32); \
            memset(b, 0xa5, 32); \
            T value = (T)samples[i]; \
            memcpy(b + 8, &value, BYTES); \
            fn(a + 8, samples[i]); \
            if (memcmp(a, b, 32)) { printf("FAIL %s %lx\n", label, samples[i]); exit(1); } \
        } \
    }
ACCESS_CHECK(uint8_t, 1) ACCESS_CHECK(uint16_t, 2) ACCESS_CHECK(uint32_t, 4) ACCESS_CHECK(uint64_t, 8)
"#;

/// Four threads race on one word through the EvoCC sequences.
const ATOMIC_STRESS: &str = r#"
#define THREADS 4
#define ROUNDS 20000
extern unsigned long stress_add_8(void *, unsigned long, unsigned long);
extern unsigned long stress_or_8(void *, unsigned long, unsigned long);
extern unsigned long stress_xor_4(void *, unsigned long, unsigned long);
extern unsigned long stress_cas_8(void *, unsigned long, unsigned long);
extern unsigned long stress_xchg_8(void *, unsigned long, unsigned long);
static unsigned long total, bits, toggled, counter, handed;
static void *worker(void *argument) {
    unsigned long index = (unsigned long)argument;
    for (unsigned long round = 0; round < ROUNDS; ++round) {
        stress_add_8(&total, 3, 0);
        stress_or_8(&bits, 1UL << (index * 8 + (round & 7)), 0);
        stress_xor_4(&toggled, 1UL << (index * 8), 0);
        unsigned long old;
        do {
            old = __atomic_load_n(&counter, __ATOMIC_RELAXED);
        } while (stress_cas_8(&counter, old + 1, old) != old);
        unsigned long mine = stress_xchg_8(&handed, index + 1, 0);
        if (mine > THREADS) abort();
    }
    return 0;
}
static int stress(void) {
    pthread_t threads[THREADS];
    for (unsigned long i = 0; i < THREADS; ++i) pthread_create(&threads[i], 0, worker, (void *)i);
    for (unsigned long i = 0; i < THREADS; ++i) pthread_join(threads[i], 0);
    unsigned long expected_bits = 0;
    for (unsigned long i = 0; i < THREADS; ++i) expected_bits |= 0xffUL << (i * 8);
    unsigned long expected_toggle = 0;
    if (ROUNDS % 2) for (unsigned long i = 0; i < THREADS; ++i) expected_toggle |= 1UL << (i * 8);
    if (total != 3UL * THREADS * ROUNDS || bits != expected_bits || toggled != expected_toggle ||
        counter != (unsigned long)THREADS * ROUNDS || handed < 1 || handed > THREADS) {
        printf("FAIL stress total=%lu bits=%lx toggled=%lx counter=%lu handed=%lu\n", total, bits,
               toggled, counter, handed);
        return 1;
    }
    return 0;
}
"#;

#[test]
fn atomic_sequences_match_gcc_builtins_and_race_correctly() {
    use std::fmt::Write as _;
    let mut assembly = String::new();
    let mut checks = String::new();
    let mut declarations = String::new();
    let mut emitted_text = String::new();
    for (operation, op_name) in OPERATIONS {
        for (kind, bytes) in WIDTHS {
            for (order, order_name) in ORDERS {
                if matches!(order, AtomicOrder::Release) && operation != AtomicRmwOp::Exchange {
                    // A release order on every operation is one test of the
                    // exchange; the lock prefix gives the others the same code.
                    continue;
                }
                let name = format!("rmw_{op_name}_{bytes}_{order_name}");
                let function = read_modify_write(&name, operation, kind, order);
                let emitted = isa::x86_64::emit::emit_function(&function).unwrap();
                emitted_text.push_str(&emitted);
                assembly.push_str(&emitted);
                writeln!(
                    declarations,
                    "extern unsigned long {name}(void *, unsigned long, unsigned long);"
                )
                .unwrap();
                writeln!(checks, "check_{op_name}_{bytes}({name}, \"{name}\");").unwrap();
            }
        }
    }
    for (kind, bytes) in WIDTHS {
        for (order, order_name) in ORDERS {
            for load in [true, false] {
                let valid = if load {
                    !matches!(order, AtomicOrder::Release)
                } else {
                    !matches!(order, AtomicOrder::Acquire)
                };
                if !valid {
                    continue;
                }
                let what = if load { "load" } else { "store" };
                let name = format!("{what}_{bytes}_{order_name}");
                let function = atomic_access(&name, load, kind, order);
                let emitted = isa::x86_64::emit::emit_function(&function).unwrap();
                emitted_text.push_str(&emitted);
                assembly.push_str(&emitted);
                if load {
                    writeln!(declarations, "extern unsigned long {name}(void *);").unwrap();
                } else {
                    writeln!(declarations, "extern void {name}(void *, unsigned long);").unwrap();
                }
                writeln!(checks, "check_{what}_{bytes}({name}, \"{name}\");").unwrap();
            }
        }
    }
    // The race: one function per sequence, as the stress driver names them.
    for (name, operation, kind) in [
        ("stress_add_8", AtomicRmwOp::Add, LoadKind::X),
        ("stress_or_8", AtomicRmwOp::Or, LoadKind::X),
        ("stress_xor_4", AtomicRmwOp::Xor, LoadKind::W),
        ("stress_cas_8", AtomicRmwOp::CompareExchange, LoadKind::X),
        ("stress_xchg_8", AtomicRmwOp::Exchange, LoadKind::X),
    ] {
        let function = read_modify_write(name, operation, kind, AtomicOrder::SeqCst);
        assembly.push_str(&isa::x86_64::emit::emit_function(&function).unwrap());
    }
    // The shapes of the design table: locked read-modify-write instructions, an
    // exchange for a sequentially consistent store, plain moves for the rest.
    for needle in [
        "lock xaddq",
        "lock cmpxchgq",
        "lock cmpxchgb",
        "xchgq",
        "xchgb",
        "negl",
    ] {
        assert!(emitted_text.contains(needle), "missing {needle}");
    }
    assembly.push_str(".section .note.GNU-stack,\"\",@progbits\n");
    let directory = std::env::temp_dir().join(format!("evocc-x86-atomics-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(directory.join("subject.s"), assembly).unwrap();
    let driver = format!(
        "{ATOMIC_DRIVER}\n{ATOMIC_STRESS}\n{declarations}\nint main(void) {{ {checks} \
         if (stress()) return 1; puts(\"atomics agree\"); return 0; }}\n"
    );
    std::fs::write(directory.join("driver.c"), driver).unwrap();
    let llvm = Command::new("clang")
        .args(["-target", "x86_64-unknown-linux-gnu", "-c"])
        .arg(directory.join("subject.s"))
        .arg("-o")
        .arg(directory.join("llvm.o"))
        .output()
        .unwrap();
    assert!(
        llvm.status.success(),
        "{llvm:?}; retained {}",
        directory.display()
    );
    let output = Command::new("/usr/local/bin/container")
        .args(["run", "--rm", "--platform", "linux/amd64", "--network", "none", "--cpus", "4", "--memory", "2G", "-v"])
        .arg(format!("{}:/work", directory.display()))
        .args(["-w", "/work", "evo-nexlab-amd64:sealed", "sh", "-ec",
            "gcc-14 -c subject.s -o gnu.o; objdump -d --no-show-raw-insn gnu.o > disassembly; \
             for object in gnu.o llvm.o; do gcc-14 -O1 -pthread driver.c $object -o probe; ./probe; done"])
        .output().unwrap();
    assert!(
        output.status.success(),
        "{}\n{}\nretained {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
        directory.display()
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout)
            .matches("atomics agree")
            .count(),
        2
    );
    let disassembly = std::fs::read_to_string(directory.join("disassembly")).unwrap();
    for mnemonic in ["lock xadd", "lock cmpxchg", "xchg"] {
        assert!(disassembly.contains(mnemonic), "missing {mnemonic}");
    }
    std::fs::remove_dir_all(directory).unwrap();
}

// ---------------------------------------------------------------------------
// Register pairs (`ldp` and `stp`)
// ---------------------------------------------------------------------------

/// `unsigned long f(void *base, unsigned long a, unsigned long b)`: store the
/// pair at `offset`, load it back into two other registers, and return
/// `first + 3 * second` so that a swapped pair shows.
fn pair_round_trip(name: &str, offset: i64, volatile: bool) -> Allocated {
    let r = |id| VReg::new(id, RegClass::Gpr64);
    let (base, a, b, first, second, triple, sum) = (r(0), r(1), r(2), r(3), r(4), r(5), r(6));
    let product = r(7);
    pipeline(&MFunction {
        name: name.into(),
        blocks: vec![MBlock {
            id: 0,
            args: vec![base, a, b],
            insts: vec![
                MInst::Stp {
                    rt1: a,
                    rt2: b,
                    base,
                    offset,
                    writeback: false,
                    volatile,
                },
                MInst::Ldp {
                    rt1: first,
                    rt2: second,
                    base,
                    offset,
                    writeback: false,
                    volatile,
                },
                MInst::MovImm {
                    dst: triple,
                    imm: 3,
                },
                MInst::Binary {
                    op: BinOp::Mul,
                    dst: product,
                    lhs: second,
                    rhs: triple,
                    width: Width::X,
                },
                MInst::Binary {
                    op: BinOp::Add,
                    dst: sum,
                    lhs: first,
                    rhs: product,
                    width: Width::X,
                },
            ],
            term: MTerm::Ret { values: vec![sum] },
        }],
    })
}

#[test]
fn register_pairs_store_and_load_two_eight_byte_words() {
    let offsets = [0_i64, 8, 16, -16, 24, 496, -512];
    let mut assembly = String::new();
    let mut checks = String::new();
    let mut declarations = String::new();
    for (index, offset) in offsets.iter().copied().enumerate() {
        for volatile in [false, true] {
            let name = format!("pair_{index}_{}", u8::from(volatile));
            let emitted =
                isa::x86_64::emit::emit_function(&pair_round_trip(&name, offset, volatile))
                    .unwrap();
            assert!(emitted.contains(&format!("{offset}(")), "{emitted}");
            assert!(emitted.contains(&format!("{}(", offset + 8)), "{emitted}");
            assembly.push_str(&emitted);
            writeln!(
                declarations,
                "extern unsigned long {name}(void *, unsigned long, unsigned long);"
            )
            .unwrap();
            writeln!(checks, "check({name}, {offset});").unwrap();
        }
    }
    assembly.push_str(".section .note.GNU-stack,\"\",@progbits\n");
    let directory = std::env::temp_dir().join(format!("evocc-x86-pairs-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(directory.join("subject.s"), assembly).unwrap();
    std::fs::write(
        directory.join("driver.c"),
        format!(
            r#"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
{declarations}
typedef unsigned long (*pair_fn)(void *, unsigned long, unsigned long);
static void check(pair_fn fn, long offset) {{
    static const unsigned long samples[] = {{0, 1, ~0UL, 0x123456789abcdef0UL, 0x8000000000000000UL}};
    for (unsigned i = 0; i < 5; ++i)
        for (unsigned j = 0; j < 5; ++j) {{
            unsigned char memory[8192] __attribute__((aligned(16)));
            memset(memory, 0x5a, sizeof memory);
            unsigned char *base = memory + 4096;
            unsigned long a = samples[i], b = samples[j];
            unsigned long got = fn(base, a, b);
            unsigned char expected[8192];
            memset(expected, 0x5a, sizeof expected);
            memcpy(expected + 4096 + offset, &a, 8);
            memcpy(expected + 4096 + offset + 8, &b, 8);
            if (got != a + 3 * b || memcmp(memory, expected, sizeof memory)) abort();
        }}
}}
int main(void) {{ {checks} puts("pairs agree"); return 0; }}
"#
        ),
    )
    .unwrap();
    let llvm = Command::new("clang")
        .args(["-target", "x86_64-unknown-linux-gnu", "-c"])
        .arg(directory.join("subject.s"))
        .arg("-o")
        .arg(directory.join("llvm.o"))
        .output()
        .unwrap();
    assert!(
        llvm.status.success(),
        "{llvm:?}; retained {}",
        directory.display()
    );
    let output = Command::new("/usr/local/bin/container")
        .args(["run", "--rm", "--platform", "linux/amd64", "--network", "none", "--cpus", "2", "--memory", "2G", "-v"])
        .arg(format!("{}:/work", directory.display()))
        .args(["-w", "/work", "evo-nexlab-amd64:sealed", "sh", "-ec",
            "gcc-14 -c subject.s -o gnu.o; for object in gnu.o llvm.o; do gcc-14 driver.c $object -o probe; ./probe; done"])
        .output().unwrap();
    assert!(
        output.status.success(),
        "{output:?}; retained {}",
        directory.display()
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout)
            .matches("pairs agree")
            .count(),
        2
    );
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_string_copy_refuses_operands_in_the_registers_it_writes() {
    // More than 64 bytes copy with `rep movsb`, which writes %rcx, %rsi and %rdi.
    for which in [0, 1] {
        for number in [1, 6, 7] {
            let mut allocated = copy("forged", 100, 8, CopyVolatility::None);
            let (dst, src) = allocated
                .blocks
                .iter()
                .flat_map(|block| &block.insts)
                .find_map(|inst| match inst {
                    MInst::MemCopy { dst, src, .. } => Some((*dst, *src)),
                    _ => None,
                })
                .unwrap();
            allocated.assignment.insert([dst, src][which].id, number);
            let refused = isa::x86_64::emit::emit_function(&allocated).unwrap_err();
            assert!(refused.contains("E4020"), "{refused}");
        }
    }
}
