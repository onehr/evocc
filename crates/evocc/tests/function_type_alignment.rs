//! `__alignof__` and `_Alignof` of a function and of a function type on the
//! four targets (M6b). GCC 14 gives a function the boundary of the target
//! (4 bytes on AArch64, 2 on RISC-V64, 1 on x86-64), and an `aligned`
//! attribute that stands in the declaration specifiers belongs to the return
//! type, so it does not raise the alignment of the function type. A function
//! designator carries the alignment of its declaration. Apple clang keeps the
//! alignment of a typedef of a function type, for the type and for a function
//! declared through it.

mod four_targets;
use four_targets::{expect_agreement, run, Target};

fn source(target: Target) -> String {
    // Apple clang ignores an attribute in a type name that names no function.
    let plain_type = if target == Target::Aarch64Darwin {
        ""
    } else {
        "printf(\"plain %zu\\n\", (size_t)__alignof__(int __attribute__((aligned(8)))));"
    };
    format!(
        r#"
#include <stdio.h>
typedef int __attribute__((aligned(16))) T6(void);
int __attribute__((aligned(8))) f1(void) {{ return 1; }}
__attribute__((aligned(8))) int f2(void) {{ return 2; }}
int f3(void) __attribute__((aligned(8)));
int f3(void) {{ return 3; }}
T6 f6;
int f6(void) {{ return 6; }}
int f7(void) {{ return 7; }}
int __attribute__((aligned(8))) f8(void);
int main(void)
{{
    printf("designators %zu %zu %zu %zu %zu %zu\n", (size_t)__alignof__(f1), (size_t)__alignof__(f2),
           (size_t)__alignof__(f3), (size_t)__alignof__(f6), (size_t)__alignof__(f7), (size_t)__alignof__(f8));
    printf("types %zu %zu %zu\n", (size_t)__alignof__(int __attribute__((aligned(8))) (void)),
           (size_t)__alignof__(int (void)), (size_t)__alignof__(T6));
    printf("c11 %zu %zu\n", (size_t)_Alignof(T6), (size_t)_Alignof(__typeof__(f1)));
    {plain_type}
    return 0;
}}
"#
    )
}

#[test]
fn the_alignment_of_a_function_and_of_a_function_type_follows_the_reference_compiler() {
    let outcomes = run(
        "function-alignment",
        &Target::ALL,
        &["-O0", "-O2"],
        &source,
    );
    expect_agreement(&outcomes);
}
