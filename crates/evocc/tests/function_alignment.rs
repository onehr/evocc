//! `__alignof__` of a function (M6a): the alignment of a function of the
//! target, as GCC 14 gives it. It is 2 on RISC-V64 (RV64GC has the C
//! extension), 1 on x86-64 and 4 on AArch64, and an `aligned` attribute raises
//! it. The value is a constant expression and a value at run time.

#[path = "riscv64_lane/mod.rs"]
mod riscv64;
#[path = "x86_64_lane/mod.rs"]
mod x86_64;

fn program(expected: &str) -> String {
    format!(
        r#"
#include <stdio.h>
int f(void) {{ return 0; }}
static int g(void) {{ return 1; }}
int __attribute__((aligned(32))) h(void) {{ return 2; }}
_Static_assert(__alignof__(f) == {expected}, "the alignment of a function");
_Static_assert(__alignof__(int (void)) == {expected}, "the alignment of a function type");
int main(void)
{{
    printf("%lu %lu %lu %lu %lu %lu\n", (unsigned long)__alignof__(f), (unsigned long)__alignof__(g),
           (unsigned long)__alignof__(int (void)), (unsigned long)__alignof__(main),
           (unsigned long)__alignof__(h), (unsigned long)__alignof__(int (*)(void)));
    return f() + g() + h() - 3;
}}
"#
    )
}

#[test]
fn a_function_has_the_alignment_of_gcc_14_on_riscv64() {
    let directory = riscv64::directory("alignof");
    let source = program("2");
    std::fs::write(directory.join("gcc.c"), &source).unwrap();
    for level in ["-O0", "-O2"] {
        riscv64::compile(&directory, &format!("evo{level}"), &[level], &source);
    }
    let mut script = String::from(riscv64::TOOLS);
    script.push_str("$GCC -static gcc.c -o gcc\nqemu-riscv64 ./gcc > gcc.out\n");
    for level in ["-O0", "-O2"] {
        script.push_str(&format!(
            "$AS evo{level}.s -o evo{level}.o\n$GCC -static evo{level}.o -o evo{level}\n\
             qemu-riscv64 ./evo{level} > evo{level}.out\n\
             $CLANG -c evo{level}.s -o evo{level}.llvm.o\n"
        ));
    }
    riscv64::expect_success("RISC-V64", &riscv64::qemu(&directory, &script), &directory);
    assert_eq!(riscv64::printed(&directory, "gcc.out"), "2 2 2 2 32 8\n");
    for level in ["-O0", "-O2"] {
        assert_eq!(
            riscv64::printed(&directory, &format!("evo{level}.out")),
            "2 2 2 2 32 8\n",
            "{level}; retained {}",
            directory.display()
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_function_has_the_alignment_of_gcc_14_on_x86_64() {
    let directory = x86_64::directory("alignof");
    let source = program("1");
    std::fs::write(directory.join("gcc.c"), &source).unwrap();
    for level in ["-O0", "-O2"] {
        x86_64::compile(&directory, &format!("evo{level}"), &[level], &source);
    }
    let build = "set -e\ngcc-14 -O0 gcc.c -o gcc\n./gcc > gcc.out\n\
                 for l in -O0 -O2; do gcc-14 evo$l.s -o evo$l; ./evo$l > evo$l.out; done\n";
    x86_64::expect_success("x86-64", &x86_64::amd64(&directory, build), &directory);
    assert_eq!(x86_64::printed(&directory, "gcc.out"), "1 1 1 1 32 8\n");
    for level in ["-O0", "-O2"] {
        assert_eq!(
            x86_64::printed(&directory, &format!("evo{level}.out")),
            "1 1 1 1 32 8\n",
            "{level}; retained {}",
            directory.display()
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}
