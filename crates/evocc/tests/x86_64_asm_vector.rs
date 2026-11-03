//! The `x` constraint of an `asm` operand with a GNU vector on x86-64 (M6b).
//! A vector of 8 or 16 bytes lives in an SSE register, as a `float` or a
//! `double` does: the output, read-write and early-clobber forms, a register
//! variable on `xmm1` and a clobber. GCC 14 is the oracle: every build prints
//! the same bytes at -O0 and -O2, under Rosetta and under QEMU.

mod x86_64_lane;
use x86_64_lane::{amd64, compile, directory, evocc, expect_success, printed, qemu, TARGET};

const VECTORS: &str = r#"
#include <stdio.h>
typedef int v4si __attribute__((vector_size(16)));
typedef unsigned char v16qi __attribute__((vector_size(16)));
typedef short v4hi __attribute__((vector_size(8)));
static v4si add(v4si a, v4si b) { __asm__("paddd %1, %0" : "+x"(a) : "x"(b)); return a; }
static v16qi sat(v16qi a, v16qi b) { v16qi r; __asm__("movdqa %1, %0\n\tpaddusb %2, %0" : "=&x"(r) : "x"(a), "x"(b)); return r; }
static v4hi narrow(v4hi a, v4hi b) { v4hi r = a; __asm__("paddw %1, %0" : "+x"(r) : "x"(b)); return r; }
static v4si shifted(v4si a) { register v4si v __asm__("xmm1") = a; __asm__ volatile("pslld $1, %0" : "+x"(v)); return v; }
static v4si clobbering(v4si a) { __asm__ volatile("pxor %%xmm5, %%xmm5" ::: "xmm5"); return a + a; }
static v4si many(v4si a, v4si b, v4si c, v4si d)
{
    v4si e = a + b, f = c + d;
    __asm__("paddd %1, %0" : "+x"(e) : "x"(f));
    return e + a + b + c + d;
}
int main(void)
{
    v4si x = { 1, -2, 3, 0x7fffffff }, y = { 10, 20, 30, 1 };
    v16qi p = { 250, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 255 }, q = { 10, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1 };
    v4hi s = { 1, 2, -3, 32767 }, t = { 10, 20, 30, 1 };
    v4si a = add(x, y), c = shifted(x), k = clobbering(y), m = many(y, y, y, y);
    v16qi b = sat(p, q);
    v4hi n = narrow(s, t);
    printf("add %d %d %d %d shift %d %d %d %d\n", a[0], a[1], a[2], a[3], c[0], c[1], c[2], c[3]);
    printf("clobber %d %d %d %d many %d %d %d %d\n", k[0], k[1], k[2], k[3], m[0], m[1], m[2], m[3]);
    printf("sat");
    for (int i = 0; i < 16; i++) printf(" %d", b[i]);
    printf("\nnarrow %d %d %d %d\n", n[0], n[1], n[2], n[3]);
    return 0;
}
"#;

#[test]
fn a_vector_operand_of_x_runs_as_gcc_14_runs_it() {
    let directory = directory("asm-vector");
    std::fs::write(directory.join("vectors.c"), VECTORS).unwrap();
    for level in ["-O0", "-O2"] {
        compile(&directory, &format!("vectors{level}"), &[level], VECTORS);
    }
    let build = "set +e\nfail=0\n\
        gcc-14 -O0 vectors.c -o vectors.gcc || fail=1\n\
        gcc-14 -O0 -static vectors.c -o vectors.gcc.static || fail=1\n\
        for l in -O0 -O2; do\n\
          gcc-14 vectors$l.s -o vectors$l.evocc || fail=1\n\
          gcc-14 -static vectors$l.s -o vectors$l.evocc.static || fail=1\n\
        done\n\
        ./vectors.gcc > vectors.gcc.rosetta 2>&1\n\
        ./vectors-O0.evocc > vectors-O0.rosetta 2>&1\n\
        ./vectors-O2.evocc > vectors-O2.rosetta 2>&1\n\
        exit $fail\n";
    expect_success("build and Rosetta", &amd64(&directory, build), &directory);
    let script = "qemu-x86_64 -cpu qemu64 ./vectors.gcc.static > vectors.gcc.qemu 2>&1\n\
        qemu-x86_64 -cpu qemu64 ./vectors-O0.evocc.static > vectors-O0.qemu 2>&1\n\
        qemu-x86_64 -cpu qemu64 ./vectors-O2.evocc.static > vectors-O2.qemu 2>&1\ntrue\n";
    expect_success("QEMU", &qemu(&directory, script), &directory);
    for runtime in ["rosetta", "qemu"] {
        let oracle = printed(&directory, &format!("vectors.gcc.{runtime}"));
        assert_eq!(oracle.lines().count(), 4, "GCC printed {oracle:?}");
        for level in ["-O0", "-O2"] {
            assert_eq!(
                printed(&directory, &format!("vectors{level}.{runtime}")),
                oracle,
                "{level} {runtime}; retained {}",
                directory.display()
            );
        }
    }
    std::fs::remove_dir_all(directory).unwrap();
}

/// A vector of more than 16 bytes has no SSE register under `x`, and neither
/// has a vector of fewer than 8. A vector of floating lanes is outside the
/// subset of every target (EvoMIR 4.6).
#[test]
fn an_operand_that_x_cannot_hold_is_refused() {
    for source in [
        "typedef int v8 __attribute__((vector_size(32)));\nv8 f(v8 a) { __asm__(\"\" : \"+x\"(a)); return a; }",
        "typedef short v2 __attribute__((vector_size(4)));\nv2 f(v2 a) { __asm__(\"\" : \"+x\"(a)); return a; }",
        "typedef float v4 __attribute__((vector_size(16)));\nv4 f(v4 a) { __asm__(\"\" : \"+x\"(a)); return a; }",
    ] {
        let output = evocc(&[TARGET, "--emit=asm", "/dev/stdin"], source);
        let text = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{source}: {text}");
        assert!(text.contains("error[E3021]"), "{source}: {text}");
    }
}
