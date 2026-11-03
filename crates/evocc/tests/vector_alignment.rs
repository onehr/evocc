//! The alignment of a GNU vector on the Linux targets (M6b). GCC 14 aligns a
//! vector to its size on x86-64 and to at most 16 bytes on AArch64 and
//! RISC-V64. On x86-64 `__alignof__` gives that alignment and `_Alignof` at
//! most 16, unless an attribute aligned the type; so a record with a vector
//! of 32 bytes has `__alignof__` 32 and `_Alignof` 16. A global, a local and
//! a member sit at the alignment of their type.

mod four_targets;
use four_targets::{expect_agreement, run, Target};

const PROGRAM: &str = r#"
#include <stdio.h>
#include <stddef.h>
typedef signed char v1 __attribute__((vector_size(1)));
typedef signed char v2 __attribute__((vector_size(2)));
typedef signed char v4 __attribute__((vector_size(4)));
typedef signed char v8 __attribute__((vector_size(8)));
typedef signed char v16 __attribute__((vector_size(16)));
typedef signed char v32 __attribute__((vector_size(32)));
typedef signed char v64 __attribute__((vector_size(64)));
typedef int i128 __attribute__((vector_size(128)));
typedef double d64 __attribute__((vector_size(64)));
typedef signed char v32a __attribute__((vector_size(32), aligned(64)));
typedef signed char v32p __attribute__((vector_size(32), aligned(8)));
struct S1 { char c; v32 v; };
struct S2 { v64 v; char c; };
struct S3 { v32a v; };
struct S4 { v32 v[2]; };
struct S5 { char c; v16 v; };
struct S6 { char c; v8 v; short s; };
struct S7 { char c; } __attribute__((aligned(64)));
struct S8 { v32 v; } __attribute__((aligned(64)));
struct S9 { v32 v; char c __attribute__((aligned(128))); };
union U1 { char c; v32 v; };
union U2 { char c; d64 v; };
#define ALIGNED(p) ((unsigned long)(p) % __alignof__(*(p)) == 0)
#define P(T) printf(#T " %zu %zu %zu\n", sizeof(T), (size_t)__alignof__(T), (size_t)_Alignof(T))
v32 global32;
v64 global64;
char between;
d64 global_d;
int main(void)
{
    P(v1); P(v2); P(v4); P(v8); P(v16); P(v32); P(v64); P(i128); P(d64); P(v32a); P(v32p);
    P(struct S1); P(struct S2); P(struct S3); P(struct S4); P(struct S5); P(struct S6);
    P(struct S7); P(struct S8); P(struct S9); P(union U1); P(union U2);
    P(v32[3]); P(struct S1[2]);
    printf("offsets %zu %zu %zu %zu %zu\n", offsetof(struct S1, v), offsetof(struct S2, c), offsetof(struct S4, v[1]),
           offsetof(struct S5, v), offsetof(struct S6, s));
    v32 local32; v64 local64; char gap; d64 local_d; struct S1 record; struct S8 over;
    printf("globals %d %d %d\n", ALIGNED(&global32), ALIGNED(&global64), ALIGNED(&global_d));
    printf("locals %d %d %d %d %d\n", ALIGNED(&local32), ALIGNED(&local64), ALIGNED(&local_d), ALIGNED(&record), ALIGNED(&over));
    (void)between; (void)gap;
    return 0;
}
"#;

#[test]
fn the_alignment_of_a_vector_follows_gcc_14_on_the_linux_targets() {
    let outcomes = run("vector-alignment", &Target::LINUX, &["-O0", "-O2"], &|_| {
        PROGRAM.to_owned()
    });
    for outcome in &outcomes {
        assert!(
            outcome.oracle.lines().count() > 20,
            "{:?}: {}",
            outcome.target,
            outcome.oracle
        );
    }
    expect_agreement(&outcomes);
}
