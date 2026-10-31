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
