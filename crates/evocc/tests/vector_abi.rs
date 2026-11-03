//! GNU vectors across a call on x86-64 and RISC-V64 (M6b): each size from 1 to
//! 64 bytes as a parameter, a result, a record member and a variadic argument.
//! Six builds of a callee (GCC 14, Clang 19 and EvoCC at -O0 and -O2) meet six
//! builds of a driver in all 36 pairs, and every pair prints what the pair of
//! GCC 14 at -O0 prints. The shapes where Clang 19 passes a vector another way
//! than GCC 14 (a vector with one `double` lane and a vector over 16 bytes as a
//! result on x86-64; the layout of a vector over 16 bytes in a record on
//! RISC-V64) run in the 16 pairs of GCC 14 and EvoCC only; the Clang pairs of
//! those shapes are written to the retained directory and not asserted.

mod riscv64_lane;
mod x86_64_lane;

use std::path::Path;

/// A type: a name, the element and the size in bytes.
type VectorType = (&'static str, &'static str, u32);

/// A group of types, its label, and whether Clang 19 takes part in its pairs.
type Group = (&'static str, Vec<VectorType>, bool);

/// The compiler of the lane for EvoCC: the directory, the unit, the options and the source.
type Compile = dyn Fn(&Path, &str, &[&str], &str);

/// The types of the program.
const TYPES: &[VectorType] = &[
    ("c1", "signed char", 1),
    ("c2", "signed char", 2),
    ("s2", "short", 2),
    ("c4", "signed char", 4),
    ("s4", "short", 4),
    ("i4", "int", 4),
    ("c8", "signed char", 8),
    ("s8", "short", 8),
    ("i8", "int", 8),
    ("l8", "long long", 8),
    ("f8", "float", 8),
    ("c16", "signed char", 16),
    ("s16", "short", 16),
    ("i16", "int", 16),
    ("l16", "long long", 16),
    ("f16", "float", 16),
    ("d16", "double", 16),
    ("q16", "__int128", 16),
    ("i32", "int", 32),
    ("d32", "double", 32),
    ("c32", "signed char", 32),
    ("i64", "int", 64),
    ("f64", "float", 64),
    ("l64", "long long", 64),
];

/// Shapes whose placement Clang 19 does not share with GCC 14.
fn clang_differs(name: &str, bytes: u32, riscv: bool) -> bool {
    if riscv {
        bytes > 16
    } else {
        bytes > 16 || name == "d8"
    }
}

const EXTRA: &[VectorType] = &[("d8", "double", 8)];

/// GCC 14 at -O0 loses the upper eightbyte of a record that holds one
/// `__int128` vector, as an argument and as a result; -O2 and Clang 19 keep
/// it. The record of that one type is not part of the program.
fn has_single_member_record(name: &str) -> bool {
    name != "q16"
}

fn declarations(types: &[VectorType]) -> String {
    let mut text = String::from("#include <stdarg.h>\n");
    for (name, element, bytes) in types {
        text.push_str(&format!(
            "typedef {element} {name} __attribute__((vector_size({bytes})));\n\
             struct R1_{name} {{ {name} m; }};\nstruct R2_{name} {{ {name} m; int x; }};\n\
             struct R3_{name} {{ int x; {name} m; }};\nstruct R4_{name} {{ {name} a, b; }};\n\
             struct R5_{name} {{ char c; {name} m; }};\n"
        ));
    }
    text
}

/// The callee: a shape returns one of its arguments, picked by a number, so
/// that the driver reads every position and no vector operation takes part.
fn callee(types: &[VectorType]) -> String {
    let mut text = declarations(types);
    for (name, _, _) in types {
        let t = name;
        let r1_callee = if has_single_member_record(name) {
            format!("struct R1_{t} r1_{t}(struct R1_{t} r) {{ return r; }}")
        } else {
            String::new()
        };
        text.push_str(&format!(
            "{t} id_{t}({t} a) {{ return a; }}\n\
             {t} two_{t}(int i, {t} a, double d, {t} b, long l) {{ return d > 5.0 || l == 8 ? (i & 1 ? a : b) : (i & 1 ? b : a); }}\n\
             {t} ten_{t}(int k, {t} a1, {t} a2, {t} a3, {t} a4, {t} a5, {t} a6, {t} a7, {t} a8, {t} a9, {t} a10, {t} a11)\n\
             {{ switch (k) {{ case 0: return a1; case 1: return a2; case 2: return a3; case 3: return a4; case 4: return a5; case 5: return a6;\n\
             case 6: return a7; case 7: return a8; case 8: return a9; case 9: return a10; default: return a11; }} }}\n\
             {t} stk_{t}(long l1, long l2, long l3, long l4, long l5, long l6, long l7, {t} a, long x, {t} b) {{ return x & 1 ? a : b; }}\n\
             {r1_callee}\n\
             struct R2_{t} r2_{t}(struct R2_{t} r) {{ r.x += 1; return r; }}\n\
             struct R3_{t} r3_{t}(struct R3_{t} r) {{ r.x += 2; return r; }}\n\
             struct R4_{t} r4_{t}(struct R4_{t} r) {{ {t} s = r.a; r.a = r.b; r.b = s; return r; }}\n\
             struct R5_{t} r5_{t}(struct R5_{t} r) {{ r.c += 3; return r; }}\n\
             {t} va_{t}(int n, ...) {{ va_list ap; va_start(ap, n); {t} s = va_arg(ap, {t}); double d = va_arg(ap, double); \
             {t} u = va_arg(ap, {t}); va_end(ap); return d > 1.0 && (n & 1) ? s : u; }}\n\
             extern void sink_{t}(int, ...);\n\
             void send_{t}({t} a, {t} b) {{ sink_{t}(2, a, 1.5, b); }}\n"
        ));
    }
    text
}

/// The driver: it fills the values from a generator, calls every shape and
/// prints a hash for each type.
fn driver(types: &[VectorType]) -> String {
    let mut text = declarations(types);
    text.push_str(
        "#include <stdio.h>\n#include <string.h>\n\
         static unsigned long long seed = 88172645463325252ULL;\n\
         static unsigned next(void) { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; return (unsigned)(seed >> 24); }\n\
         static unsigned long long mix(unsigned long long acc, const void *p, unsigned n)\n\
         { const unsigned char *q = p; for (unsigned i = 0; i < n; i++) acc = (acc ^ q[i]) * 1099511628211ULL; return acc; }\n\
         #define FILL(x) do { unsigned char fill_bytes[sizeof x]; for (unsigned fill_k = 0; fill_k < sizeof fill_bytes; fill_k++) fill_bytes[fill_k] = (unsigned char)next(); memcpy(&x, fill_bytes, sizeof fill_bytes); } while (0)\n",
    );
    for (name, _, _) in types {
        let t = name;
        text.push_str(&format!(
            "extern {t} id_{t}({t}); extern {t} two_{t}(int, {t}, double, {t}, long);\n\
             extern {t} ten_{t}(int, {t}, {t}, {t}, {t}, {t}, {t}, {t}, {t}, {t}, {t}, {t});\n\
             extern {t} stk_{t}(long, long, long, long, long, long, long, {t}, long, {t});\n\
             extern struct R1_{t} r1_{t}(struct R1_{t}); extern struct R2_{t} r2_{t}(struct R2_{t});\n\
             extern struct R3_{t} r3_{t}(struct R3_{t}); extern struct R4_{t} r4_{t}(struct R4_{t});\n\
             extern struct R5_{t} r5_{t}(struct R5_{t}); extern {t} va_{t}(int, ...);\n\
             extern void send_{t}({t}, {t});\n\
             static {t} first_{t}, second_{t};\n\
             void sink_{t}(int n, ...) {{ va_list ap; va_start(ap, n); first_{t} = va_arg(ap, {t}); double d = va_arg(ap, double); \
             second_{t} = va_arg(ap, {t}); va_end(ap); if (d != 1.5) first_{t} = second_{t}; }}\n"
        ));
    }
    text.push_str("int main(void)\n{\n    unsigned long long h;\n");
    for (name, _, _) in types {
        let t = name;
        let r1_driver = if has_single_member_record(name) {
            format!("{{ struct R1_{t} x = {{a}}; x = r1_{t}(x); h = mix(h, &x.m, sizeof x.m); }}")
        } else {
            String::new()
        };
        text.push_str(&format!(
            "    h = 14695981039346656037ULL;\n    for (int i = 0; i < 300; i++) {{\n\
             {t} a, b, c, d, e, f, g, p, q, r1v, r2v; FILL(a); FILL(b); FILL(c); FILL(d); FILL(e); FILL(f); FILL(g); FILL(p); FILL(q); FILL(r1v); FILL(r2v); {t} r;\n\
             r = id_{t}(a); h = mix(h, &r, sizeof r);\n\
             r = two_{t}(i, a, i % 3 ? 2.5 : 9.0, b, 7 + (i & 1)); h = mix(h, &r, sizeof r);\n\
             r = ten_{t}(i % 11, a, b, c, d, e, f, g, p, q, r1v, r2v); h = mix(h, &r, sizeof r);\n\
             r = stk_{t}(1, 2, 3, 4, 5, 6, 7, a, i, b); h = mix(h, &r, sizeof r);\n\
             {r1_driver}\n\
             {{ struct R2_{t} x = {{a, i}}; x = r2_{t}(x); h = mix(h, &x.m, sizeof x.m); h = mix(h, &x.x, sizeof x.x); }}\n\
             {{ struct R3_{t} x = {{i, b}}; x = r3_{t}(x); h = mix(h, &x.m, sizeof x.m); h = mix(h, &x.x, sizeof x.x); }}\n\
             {{ struct R4_{t} x = {{a, b}}; x = r4_{t}(x); h = mix(h, &x.a, sizeof x.a); h = mix(h, &x.b, sizeof x.b); }}\n\
             {{ struct R5_{t} x = {{(char)i, c}}; x = r5_{t}(x); h = mix(h, &x.c, 1); h = mix(h, &x.m, sizeof x.m); }}\n\
             r = va_{t}(3 - (i & 1), a, 1.25, b); h = mix(h, &r, sizeof r);\n\
             send_{t}(a, c); h = mix(h, &first_{t}, sizeof first_{t}); h = mix(h, &second_{t}, sizeof second_{t});\n    }}\n\
             printf(\"{t} %016llx\\n\", h);\n"
        ));
    }
    text.push_str("    return 0;\n}\n");
    text
}

const BUILDS: [&str; 6] = ["gcc0", "gcc2", "clang0", "clang2", "evo0", "evo2"];

/// The six objects of one unit, for the compilers of the image.
fn objects(unit: &str) -> String {
    format!(
        "$GCC -O0 -w -c {unit}.c -o {unit}.gcc0.o\n$GCC -O2 -w -c {unit}.c -o {unit}.gcc2.o\n\
         $CLANG -O0 -w -c {unit}.c -o {unit}.clang0.o\n$CLANG -O2 -w -c {unit}.c -o {unit}.clang2.o\n\
         $AS {unit}-evo0.s -o {unit}.evo0.o\n$AS {unit}-evo2.s -o {unit}.evo2.o\n"
    )
}

/// What a set of types prints in each of the 36 pairs: `(driver, callee, text)`.
type Pairs = Vec<(&'static str, &'static str, String)>;

fn read_pairs(directory: &Path, label: &str) -> Pairs {
    let mut pairs = Vec::new();
    for driver in BUILDS {
        for callee in BUILDS {
            let text =
                std::fs::read_to_string(directory.join(format!("{label}.{driver}.{callee}.out")))
                    .unwrap_or_else(|_| "<no output>".to_owned());
            pairs.push((driver, callee, text));
        }
    }
    pairs
}

/// Assert the pairs of one group against the pair of GCC 14 at -O0. When
/// `all` is false only the builds of GCC 14 and EvoCC take part.
fn expect_group(pairs: &Pairs, all: bool, group: &str, directory: &Path) {
    let oracle = &pairs
        .iter()
        .find(|(driver, callee, _)| *driver == "gcc0" && *callee == "gcc0")
        .unwrap()
        .2;
    assert!(
        oracle.lines().count() > 0 && oracle.contains(' '),
        "{group}: {oracle}"
    );
    for (driver, callee, text) in pairs {
        let clang = driver.starts_with("clang") || callee.starts_with("clang");
        if clang && !all {
            continue;
        }
        assert_eq!(
            text,
            oracle,
            "{group}: driver {driver} with callee {callee}; retained {}",
            directory.display()
        );
    }
}

fn compile_unit(compile: &Compile, directory: &Path, unit: &str, source: &str) {
    std::fs::write(directory.join(format!("{unit}.c")), source).unwrap();
    for (suffix, level) in [("evo0", "-O0"), ("evo2", "-O2")] {
        compile(directory, &format!("{unit}-{suffix}"), &[level], source);
    }
}

fn group_sources(riscv: bool) -> [Group; 2] {
    let mut agree = Vec::new();
    let mut differ = Vec::new();
    for entry in TYPES.iter().chain(EXTRA) {
        if clang_differs(entry.0, entry.2, riscv) {
            differ.push(*entry);
        } else {
            agree.push(*entry);
        }
    }
    [("agree", agree, true), ("differ", differ, false)]
}

fn riscv64() {
    use riscv64_lane as lane;
    let directory = lane::directory("vector-abi");
    let groups = group_sources(true);
    let mut script = String::from(lane::TOOLS);
    for (label, types, _) in &groups {
        for (unit, source) in [
            (format!("{label}-callee"), callee(types)),
            (format!("{label}-driver"), driver(types)),
        ] {
            compile_unit(&lane::compile, &directory, &unit, &source);
            script.push_str(&objects(&unit));
        }
    }
    script.push_str("set +e\nfail=0\n");
    for (label, _, _) in &groups {
        for driver in BUILDS {
            for callee in BUILDS {
                script.push_str(&format!(
                    "$GCC -static {label}-driver.{driver}.o {label}-callee.{callee}.o -o {label}.{driver}.{callee} 2> {label}.{driver}.{callee}.err || fail=1\n\
                     qemu-riscv64 ./{label}.{driver}.{callee} > {label}.{driver}.{callee}.out 2>&1\n"
                ));
            }
        }
    }
    script.push_str("exit $fail\n");
    lane::expect_success("RISC-V64", &lane::qemu(&directory, &script), &directory);
    for (label, _, all) in &groups {
        expect_group(&read_pairs(&directory, label), *all, label, &directory);
    }
    std::fs::remove_dir_all(directory).unwrap();
}

fn x86_64() {
    use x86_64_lane as lane;
    let directory = lane::directory("vector-abi");
    let groups = group_sources(false);
    let mut build = String::from("set -e\nGCC=gcc\nCLANG=clang-19\nAS='gcc -c'\n");
    let mut run = String::from("set +e\n");
    for (label, types, _) in &groups {
        for (unit, source) in [
            (format!("{label}-callee"), callee(types)),
            (format!("{label}-driver"), driver(types)),
        ] {
            compile_unit(&lane::compile, &directory, &unit, &source);
            build.push_str(&format!(
                "$GCC -O0 -w -c {unit}.c -o {unit}.gcc0.o\n$GCC -O2 -w -c {unit}.c -o {unit}.gcc2.o\n\
                 $CLANG -O0 -w -c {unit}.c -o {unit}.clang0.o\n$CLANG -O2 -w -c {unit}.c -o {unit}.clang2.o\n\
                 gcc -c {unit}-evo0.s -o {unit}.evo0.o\ngcc -c {unit}-evo2.s -o {unit}.evo2.o\n"
            ));
        }
    }
    build.push_str("set +e\nfail=0\n");
    for (label, _, _) in &groups {
        for driver in BUILDS {
            for callee in BUILDS {
                build.push_str(&format!(
                    "gcc -static {label}-driver.{driver}.o {label}-callee.{callee}.o -o {label}.{driver}.{callee} 2> {label}.{driver}.{callee}.err || fail=1\n"
                ));
                run.push_str(&format!(
                    "qemu-x86_64 -cpu qemu64 ./{label}.{driver}.{callee} > {label}.{driver}.{callee}.out 2>&1\n"
                ));
            }
        }
    }
    build.push_str("exit $fail\n");
    run.push_str("true\n");
    lane::expect_success("x86-64 build", &lane::amd64(&directory, &build), &directory);
    lane::expect_success("x86-64 QEMU", &lane::qemu(&directory, &run), &directory);
    for (label, _, all) in &groups {
        expect_group(&read_pairs(&directory, label), *all, label, &directory);
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_vector_crosses_a_call_on_riscv64_as_gcc_14_passes_it() {
    riscv64();
}

#[test]
fn a_vector_crosses_a_call_on_x86_64_as_gcc_14_passes_it() {
    x86_64();
}
