#!/usr/bin/env python3
"""Random records against the reference compilers (EvoIR 10.1.3).

layout SEED COUNT        C source: sizeof, _Alignof, offsets of plain members and
                         the bytes of each bit-field set to all ones.
abi SEED COUNT DIR       a.c, b.c and records.txt: each record crosses a call in
                         both directions. Compile a.c with EvoCC, b.c with the
                         reference, and link the two.
compare REF MINE [SRC]   Compare two layout outputs.
summary FILE...          Failed records of ABI outputs; run it in the directory
                         of records.txt.
run TARGET               Both kinds for one target, against its references.

The records carry bit-fields of every integer type, `_Bool` and enum bit-fields,
`packed`, `aligned`, `_Alignas`, `#pragma pack`, typedefs with `aligned`, nested
records and arrays of records. `--complex` adds members of the three `_Complex`
types, and `--vector` adds members of GNU vector types of 2 to 64 bytes.

The primary reference decides: Apple clang on Darwin, GCC 14 on Linux. Clang 19
is listed, and it never decides.
"""

import argparse
import random
import re
import subprocess
import sys
from pathlib import Path

PROBE_IMAGE = "evo-riscv64-probe:20261028"
AMD64_IMAGE = "evo-nexlab-amd64:sealed"
CONTAINER = "/usr/local/bin/container"

TYPES = [
    ("char", 8),
    ("signed char", 8),
    ("unsigned char", 8),
    ("short", 16),
    ("unsigned short", 16),
    ("int", 32),
    ("unsigned", 32),
    ("long long", 64),
    ("unsigned long long", 64),
]
NATURAL = {name: bits // 8 for name, bits in TYPES}
INTEGERS = ["int", "unsigned", "char", "short", "long long"]
WIDTH = {"int": 32, "unsigned": 32, "char": 8, "short": 16, "long long": 64}
# A typedef can raise or lower the alignment of the type it names.
TYPEDEFS = [
    ("tc16", "char", 16),
    ("ts4", "short", 4),
    ("ti8", "int", 8),
    ("ti1", "int", 1),
    ("tl16", "long long", 16),
    ("tl4", "long long", 4),
]
ENUMS = [("enum e1", 32), ("enum e2", 8)]
PRELUDE = [
    f"typedef {base} {name} __attribute__((aligned({align})));"
    for name, base, align in TYPEDEFS
] + [
    "enum e1 { E1A, E1B, E1C };",
    "enum __attribute__((packed)) e2 { E2A, E2B };",
]


# The GNU vector types of --vector: the name, the lane type, the bytes and the value
# of a lane. A vector of one `float` is left out, because its call convention differs
# between GCC 14 and Clang 19 and EvoCC refuses it at a call boundary.
VECTORS = [
    ("vc2", "signed char", 2, "5"),
    ("vs2", "short", 2, "-300"),
    ("vc4", "signed char", 4, "-3"),
    ("vs4", "short", 4, "-300"),
    ("vi4", "int", 4, "70000"),
    ("vc8", "signed char", 8, "65"),
    ("vs8", "short", 8, "-301"),
    ("vi8", "int", 8, "70001"),
    ("vf8", "float", 8, "1.5f"),
    ("vl8", "long long", 8, "5000000000LL"),
    ("vd8", "double", 8, "2.25"),
    ("vc16", "signed char", 16, "66"),
    ("vs16", "short", 16, "-302"),
    ("vi16", "int", 16, "70002"),
    ("vf16", "float", 16, "2.5f"),
    ("vl16", "long long", 16, "5000000001LL"),
    ("vd16", "double", 16, "3.25"),
    ("vi32", "int", 32, "70003"),
    ("vd32", "double", 32, "4.25"),
    ("vc64", "signed char", 64, "67"),
]
LANE_BYTES = {"signed char": 1, "short": 2, "int": 4, "long long": 8, "float": 4, "double": 8}
VECTOR_PRELUDE = [
    f"typedef {lane} {name} __attribute__((vector_size({size})));" for name, lane, size, _ in VECTORS
]


def vector_member(rng, index):
    """A vector member: its declaration and the (path, value, type) of each lane to set and check.
    It draws from its own generator, so that the records of a seed stay the same without --vector."""
    name, lane, size, value = rng.choice(VECTORS)
    attribute = rng.choice(["", "", "", "", " __attribute__((aligned(8)))", " __attribute__((aligned(32)))",
                            " __attribute__((packed))"])
    member = f"m{index}"
    lanes = size // LANE_BYTES[lane]
    return f"{name} {member}{attribute};", [(f"{member}[{j}]", value, lane) for j in range(lanes)]


def wrap_pack(rng, declaration):
    """A record declaration, inside `#pragma pack` for one in eight."""
    if rng.random() >= 0.125:
        return declaration
    size = rng.choice([1, 2, 4, 8])
    return f"#pragma pack(push, {size})\n{declaration}\n#pragma pack(pop)"


def record_attribute(rng, aligns):
    if rng.random() < 0.15:
        return " __attribute__((packed))"
    if rng.random() < 0.1:
        return f" __attribute__((aligned({rng.choice(aligns)})))"
    return ""


def member_attributes(rng):
    attrs = []
    if rng.random() < 0.15:
        attrs.append(f"aligned({rng.choice([1, 2, 4, 8, 16])})")
    if rng.random() < 0.08:
        attrs.append("packed")
    return f" __attribute__(({','.join(attrs)}))" if attrs else ""


def alignas(rng, base):
    """`_Alignas(N)` for a member of type `base`: it cannot lower the alignment."""
    choices = [n for n in (1, 2, 4, 8, 16) if n >= NATURAL[base]]
    return f"_Alignas({rng.choice(choices)}) "


def bit_field_type(rng):
    """A bit-field type and the width of its values: mostly integers."""
    w = rng.random()
    if w < 0.07:
        return "_Bool", 1
    if w < 0.14:
        return rng.choice(ENUMS)
    return rng.choice(TYPES)


# ---------------------------------------------------------------------------
# Layout records.
# ---------------------------------------------------------------------------


def nested_layout(rng, name):
    """A record member that can hold a bit-field: its declaration, plain and bit-field paths."""
    keyword = "union" if rng.random() < 0.25 else "struct"
    inner, plain, bits = [], [], []
    for j in range(rng.randint(1, 3)):
        member = f"f{j}"
        t, limit = rng.choice(TYPES)
        if rng.random() < 0.7:
            inner.append(f"{t} {member} : {rng.randint(1, limit)}{member_attributes(rng)};")
            bits.append(f"{name}.{member}")
        else:
            inner.append(f"{t} {member}{member_attributes(rng)};")
            plain.append(f"{name}.{member}")
    attr = record_attribute(rng, [2, 4, 8, 16])
    return f"{keyword}{attr} {{ {' '.join(inner)} }} {name};", plain, bits


def layout_member(rng, index, earlier):
    """One member: its declaration, plain paths and bit-field paths."""
    name = f"m{index}"
    kind = rng.random()
    if kind < 0.24:
        t, _ = rng.choice(TYPES)
        suffix = f"[{rng.randint(1, 3)}]" if rng.random() < 0.2 else ""
        return f"{t} {name}{suffix}{member_attributes(rng)};", [name], []
    if kind < 0.30:
        alias = rng.choice(TYPEDEFS)[0]
        return f"{alias} {name};", [name], []
    if kind < 0.34:
        t, _ = rng.choice(TYPES)
        return f"{alignas(rng, t)}{t} {name};", [name], []
    if kind < 0.42:
        declaration, plain, bits = nested_layout(rng, name)
        return declaration, [name, *plain], bits
    if kind < 0.46 and earlier:
        keyword, tag = rng.choice(earlier)
        return f"{keyword} {tag} {name}[{rng.randint(1, 2)}];", [name], []
    t, limit = bit_field_type(rng)
    if kind < 0.66:
        return f"{t} {name} : {rng.randint(1, limit)}{member_attributes(rng)};", [], [name]
    width = min(limit, rng.choice([0, 0, 1, 2, 3, rng.randint(1, limit), limit]))
    return f"{t} : {width}{member_attributes(rng)};", [], []


# The _Complex types and a value of each part: the real and the imaginary part.
COMPLEX = [
    ("float _Complex", "float", "1.5f", "-2.25f"),
    ("double _Complex", "double", "2.25", "-3.5"),
    ("long double _Complex", "long double", "3.5L", "-4.25L"),
]


def complex_member(rng, index, check=True):
    """A _Complex member: its declaration and the (path, value, type) triples to set and check.
    It draws from its own generator, so that the records of a seed stay the same without --complex."""
    t, part, re_, im = rng.choice(COMPLEX)
    name = f"m{index}"
    value = f"__builtin_complex(({part}){re_}, ({part}){im})"
    form = rng.random()
    if form < 0.6:
        return f"{t} {name};", [(name, value, t)]
    if form < 0.8:
        c = rng.randint(1, 3)
        return f"{t} {name}[{c}];", [(f"{name}[{j}]", value, t) for j in range(c)]
    return f"struct {{ char c; {t} z; }} {name};", [(f"{name}.c", "65", "char"), (f"{name}.z", value, t)]


def layout_source(seed, count, complex_types=False, vector_types=False):
    rng = random.Random(seed)
    crng = random.Random(f"complex-layout-{seed}")
    vrng = random.Random(f"vector-layout-{seed}")
    body, main, earlier = [], [], []
    for k in range(count):
        keyword = "union" if rng.random() < 0.25 else "struct"
        attr = record_attribute(rng, [2, 4, 8, 16])
        members = [layout_member(rng, i, earlier) for i in range(rng.randint(1, 6))]
        if complex_types:
            members = [
                (complex_member(crng, i)[0], [f"m{i}"], []) if crng.random() < 0.25 else m
                for i, m in enumerate(members)
            ]
        if vector_types:
            members = [
                (vector_member(vrng, i)[0], [f"m{i}"], []) if vrng.random() < 0.3 else m
                for i, m in enumerate(members)
            ]
        record = f"{keyword}{attr} r{k} {{ {' '.join(m[0] for m in members)} }};"
        body.append(wrap_pack(rng, record))
        earlier.append((keyword, f"r{k}"))
        line = [f'P("r{k}",sizeof({keyword} r{k}),_Alignof({keyword} r{k}));']
        if vector_types:
            line.append(f'O("r{k}.gnu_align",__alignof__({keyword} r{k}));')
        for _, plain, _ in members:
            line += [f'O("{p}",__builtin_offsetof({keyword} r{k},{p}));' for p in plain]
        for _, _, bits in members:
            for path in bits:
                line.append(
                    f"{{ union {{ {keyword} r{k} r; unsigned char b[sizeof({keyword} r{k})]; }} u; "
                    f'Z(u.b,sizeof u.b); u.r.{path} = -1; D("{path}",u.b,sizeof u.b); }}'
                )
        main.append(f"static void t{k}(void) {{ {' '.join(line)} }}")
    out = [
        "int printf(const char*,...);",
        'static void P(const char*n,unsigned long s,unsigned long a){printf("%s %lu %lu\\n",n,s,a);}',
        'static void O(const char*n,unsigned long o){printf(" %s @%lu\\n",n,o);}',
        "static void Z(unsigned char*b,unsigned long n){for(unsigned long i=0;i<n;i++)b[i]=0;}",
        "static void D(const char*n,const unsigned char*b,unsigned long c)"
        '{printf(" %s",n);for(unsigned long i=0;i<c;i++)printf(" %02x",b[i]);printf("\\n");}',
        *PRELUDE,
        *(VECTOR_PRELUDE if vector_types else []),
        *body,
        *main,
        "int main(void){",
        *[f"t{k}();" for k in range(count)],
        "return 0;}",
    ]
    return "\n".join(out) + "\n"


def blocks(path):
    """The output lines of each record, by record name."""
    out, current = {}, None
    for line in open(path):
        if line.startswith("r"):
            current = line.split()[0]
            out[current] = [line.rstrip()]
        elif current:
            out[current].append(line.rstrip())
    return out


def differing(reference, mine):
    a, b = blocks(reference), blocks(mine)
    return [k for k in a if a[k] != b.get(k)], a, b


def compare(reference, mine, source=None, show=12):
    """Print the records whose output differs; the names of those records."""
    bad, a, b = differing(reference, mine)
    src = {}
    for line in open(source) if source else []:
        if line.startswith(("struct", "union")):
            src[line.split("{")[0].split()[-1]] = line.rstrip()
    print(f"{reference} vs {mine}: records {len(a)}, {len(b)}; differ {len(bad)}")
    for k in bad[:show]:
        print(" ", src.get(k, k))
        print("   ref ", " | ".join(a[k]))
        print("   mine", " | ".join(b.get(k, [])))
    return bad


# ---------------------------------------------------------------------------
# Call records.
# ---------------------------------------------------------------------------


class Options:
    def __init__(
        self, int_only=False, no_variadic=False, no_long_double=False, complex_types=False, vector_types=False
    ):
        self.int_only = int_only
        self.no_variadic = no_variadic
        self.no_long_double = no_long_double
        self.complex_types = complex_types
        self.vector_types = vector_types


def abi_member(rng, index, opts, earlier):
    """One member: its declaration and the (path, value, type) triples to set and check."""
    if opts.int_only:
        floats = [("char", "66"), ("long long", "-7000000000LL")]
    else:
        floats = [("float", "1.5f"), ("double", "2.25")]
    scalars = floats + [
        ("char", "65"),
        ("short", "-300"),
        ("int", "70000"),
        ("long long", "5000000000LL"),
        ("_Bool", "1"),
        ("void *", "(void *)0x1234"),
    ]
    name = f"m{index}"
    k = rng.random()
    if k < 0.36:
        w = rng.random()
        if w < 0.45:
            t, v = rng.choice(floats)
        elif w < 0.5 and not (opts.int_only or opts.no_long_double):
            t, v = "long double", "3.5L"
        else:
            t, v = rng.choice(scalars)
        return f"{t} {name};", [(name, v, t)]
    if k < 0.46:
        t, v = rng.choice(floats)
        c = rng.randint(1, 4)
        return f"{t} {name}[{c}];", [(f"{name}[{j}]", v, t) for j in range(c)]
    if k < 0.54:
        t, v = rng.choice(floats)
        c = rng.randint(1, 3)
        inner = " ".join(f"{t} f{j};" for j in range(c))
        return f"struct {{ {inner} }} {name};", [(f"{name}.f{j}", v, t) for j in range(c)]
    if k < 0.58:
        alias, _, _ = rng.choice(TYPEDEFS)
        return f"{alias} {name};", [(name, "65", alias)]
    if k < 0.62:
        t = rng.choice(["char", "short", "int", "long long"])
        return f"{alignas(rng, t)}{t} {name};", [(name, "65", t)]
    if k < 0.68:
        a = rng.choice(INTEGERS)
        keyword = rng.choice(["struct", "union"])
        attr = record_attribute(rng, [8, 16])
        inner = f"{a} f0 : {rng.randint(2, 8)}; char f1;"
        return f"{keyword}{attr} {{ {inner} }} {name};", [(f"{name}.f0", "1", a)]
    if k < 0.72 and earlier:
        keyword, tag, sets = rng.choice(earlier)
        c = rng.randint(1, 2)
        paths = [(f"{name}[{j}].{p}", v, t) for j in range(c) for p, v, t in sets]
        return f"{keyword} {tag} {name}[{c}];", paths
    if k < 0.82:
        t = rng.choice(INTEGERS)
        return f"{t} {name} : {rng.randint(2, WIDTH[t])};", [(name, "1", t)]
    if k < 0.86:
        t, limit = rng.choice(ENUMS)
        return f"{t} {name} : {rng.randint(2, min(limit, 8))};", [(name, "1", t)]
    if k < 0.88:
        return f"_Bool {name} : 1;", [(name, "1", "_Bool")]
    if k < 0.95:
        return f"{rng.choice(['int', 'char', 'long long'])} : 0;", []
    return f"{rng.choice(['int', 'char', 'short'])} : {rng.randint(1, 8)};", []


class Call:
    """One record and the calls that carry it."""


def abi_records(seed, count, opts):
    rng = random.Random(seed)
    crng = random.Random(f"complex-abi-{seed}")
    vrng = random.Random(f"vector-abi-{seed}")
    records, earlier = [], []
    for k in range(count):
        members = [abi_member(rng, i, opts, earlier) for i in range(rng.randint(1, 5))]
        if opts.complex_types:
            members = [
                complex_member(crng, i) if crng.random() < 0.3 else m for i, m in enumerate(members)
            ]
        if opts.vector_types:
            members = [
                vector_member(vrng, i) if vrng.random() < 0.3 else m for i, m in enumerate(members)
            ]
        if not any(sets for _, sets in members):
            z = ("float z;", [("z", "1.5f", "float")])
            if opts.int_only:
                z = ("int z;", [("z", "1234", "int")])
            members.insert(0, z)
        union = rng.random() < 0.2
        packed = rng.random() < 0.08
        attr = " __attribute__((packed))" if packed else ""
        if not attr and rng.random() < 0.05:
            attr = f" __attribute__((aligned({rng.choice([8, 16])})))"
        r = Call()
        r.k, r.keyword = k, "union" if union else "struct"
        r.ref = f"{r.keyword} r{k}"
        r.record = f"{r.keyword}{attr} r{k} {{ {' '.join(m[0] for m in members)} }};"
        r.declaration = wrap_pack(rng, r.record)
        r.sets = [s for _, sets in members for s in sets]
        if union:
            r.sets = r.sets[:1]
        r.ni = rng.choice([0, 1, 2, 7, 8, 9])
        r.nf = 0 if opts.int_only else rng.choice([0, 1, 2, 7, 8, 9])
        r.var = rng.random() < 0.25 and not opts.no_variadic
        records.append(r)
        earlier.append((r.keyword, f"r{k}", r.sets))
    return records


def abi_fill(r, var):
    out = [f"{r.ref} {var};", f"__builtin_memset(&{var},0,sizeof {var});"]
    out += [f"{var}.{p} = {v};" for p, v, _ in r.sets]
    return " ".join(out)


def abi_check(r, var, tag):
    return " ".join(
        f'if ({var}.{p} != ({t})({v})) {{ printf("r{r.k} {tag} {p}\\n"); bad = 1; }}'
        for p, v, t in r.sets
    )


def abi_signature(r, name, opts):
    args = [f"int i{j}" for j in range(r.ni)] + [f"double d{j}" for j in range(r.nf)]
    args += [f"{r.ref} r", "int t0", "long long t1" if opts.int_only else "double t1"]
    return f"{r.ref} {name}({', '.join(args)})"


def abi_arguments(r, opts):
    last = 85 if opts.int_only else 8.5
    values = [str(100 + j) for j in range(r.ni)] + [f"{j}.5" for j in range(r.nf)]
    return ", ".join([*values, "r", "777", str(last)])


def abi_side(records, me, other, opts):
    """The unit `me`: it defines `me_*` and calls the `other_*` functions."""
    last = 85 if opts.int_only else 8.5
    text = [
        "int printf(const char *, ...);",
        "typedef __builtin_va_list VL;",
        f"static int {me}_bad;",
        f"int {other}_bad_get(void);",
        *PRELUDE,
        *(VECTOR_PRELUDE if opts.vector_types else []),
        *[r.declaration for r in records],
    ]
    for r in records:
        text.append(abi_signature(r, f"{other}_c{r.k}", opts) + ";")
        if r.var:
            text.append(f"int {other}_v{r.k}(int n, ...);")
        body = ["int bad = 0;"]
        body += [
            f'if (i{j} != {100 + j}) {{ printf("r{r.k} {me} i{j}\\n"); bad = 1; }}'
            for j in range(r.ni)
        ]
        body += [
            f'if (d{j} != {j}.5) {{ printf("r{r.k} {me} d{j}\\n"); bad = 1; }}'
            for j in range(r.nf)
        ]
        body.append(abi_check(r, "r", me + " param"))
        body.append(
            f'if (t0 != 777 || t1 != {last}) {{ printf("r{r.k} {me} trailing\\n"); bad = 1; }}'
        )
        body.append(f"if (bad) {me}_bad = 1;")
        text.append(abi_signature(r, f"{me}_c{r.k}", opts) + " { " + " ".join(body) + " return r; }")
        if r.var:
            text.append(
                f"int {me}_v{r.k}(int n, ...) {{ int bad = 0; VL ap; __builtin_va_start(ap, n); "
                f"{r.ref} r = __builtin_va_arg(ap, {r.ref}); int x = __builtin_va_arg(ap, int); "
                f"__builtin_va_end(ap); {abi_check(r, 'r', me + ' vararg')} "
                f'if (x != 4242 || n != 1) {{ printf("r{r.k} {me} vartrail\\n"); bad = 1; }} '
                "return bad; }"
            )
        run = [
            abi_fill(r, "r"),
            f"{r.ref} s = {other}_c{r.k}({abi_arguments(r, opts)});",
            f"int bad = {other}_bad_get();",
            abi_check(r, "s", me + " result"),
        ]
        if r.var:
            run.append(f"bad |= {other}_v{r.k}(1, r, 4242);")
        text.append(f"int {me}_t{r.k}(void) {{ " + " ".join(run) + " return bad; }")
    text.append(f"int {me}_bad_get(void) {{ int v = {me}_bad; {me}_bad = 0; return v; }}")
    return text


MAIN = """int main(void) {
  int failed = 0;
  for (unsigned i = 0; i < sizeof tests / sizeof tests[0]; i++) {
    fflush(0);
    int pid = fork();
    if (pid == 0) { int r = tests[i](); fflush(0); _exit(r ? 1 : 0); }
    int status = 0; waitpid(pid, &status, 0);
    if (status) { printf("FAIL r%u %s status %d\\n", i / 2, i % 2 ? "ref-calls-evocc" : "evocc-calls-ref", status); failed++; }
  }
  printf("failed %d of %u\\n", failed, (unsigned)(sizeof tests / sizeof tests[0]));
  return 0;
}"""


def abi_sources(seed, count, directory, opts):
    records = abi_records(seed, count, opts)
    a = abi_side(records, "a", "b", opts)
    a += [f"int b_t{r.k}(void);" for r in records]
    a.append("int fork(void); int waitpid(int, int *, int); void _exit(int); int fflush(void *);")
    tests = ",".join(f"a_t{r.k},b_t{r.k}" for r in records)
    a.append(f"static int (*const tests[])(void) = {{ {tests} }};")
    a.append(MAIN)
    directory = Path(directory)
    directory.mkdir(parents=True, exist_ok=True)
    (directory / "a.c").write_text("\n".join(a) + "\n")
    (directory / "b.c").write_text("\n".join(abi_side(records, "b", "a", opts)) + "\n")
    lines = [f"r{r.k} ni={r.ni} nf={r.nf} var={r.var} {r.record}" for r in records]
    (directory / "records.txt").write_text("\n".join(lines) + "\n")


def failed_records(output):
    """The records and the last line that an ABI output reports."""
    path = Path(output)
    text = path.read_text() if path.exists() else ""
    names = sorted(set(re.findall(r"^FAIL (r\d+)", text, re.M)), key=lambda n: int(n[1:]))
    return names, (text.strip().splitlines() or ["empty"])[-1]


def summary(outputs):
    declared = {}
    for line in open("records.txt"):
        m = re.match(r"(r\d+) (.*?) ((?:struct|union).*)", line)
        declared[m.group(1)] = m.group(3)
    for output in outputs:
        names, last = failed_records(output)
        zero = [n for n in names if ": 0;" in declared[n]]
        others = [n for n in names if n not in zero][:40]
        print(f"{output}: {last}; records {len(names)}; with zero-width {len(zero)}; others {others}")


# ---------------------------------------------------------------------------
# One target against its references.
# ---------------------------------------------------------------------------

DARWIN = "aarch64-apple-darwin"
RISCV_CC = "riscv64-linux-gnu-gcc-14 -march=rv64gc -mabi=lp64d"
RISCV_CLANG = "clang-19 --target=riscv64-linux-gnu -march=rv64gc -mabi=lp64d"
# A target: the image and its platform (none on the host), the references as
# (name, compile, link) and the command that links an EvoCC assembly and runs a program.
TARGETS = {
    DARWIN: (None, None, [("apple-clang", "clang", "clang")], "clang", ""),
    "aarch64-unknown-linux-gnu": (
        PROBE_IMAGE,
        "linux/arm64",
        [("gcc-14", "gcc-14", "gcc-14"), ("clang-19", "clang-19", "gcc-14")],
        "gcc-14",
        "",
    ),
    "riscv64-unknown-linux-gnu": (
        PROBE_IMAGE,
        "linux/arm64",
        [
            ("gcc-14", RISCV_CC, "riscv64-linux-gnu-gcc-14 -static"),
            ("clang-19", RISCV_CLANG, "riscv64-linux-gnu-gcc-14 -static"),
        ],
        "riscv64-linux-gnu-gcc-14 -static",
        "qemu-riscv64",
    ),
    "x86_64-unknown-linux-gnu": (
        AMD64_IMAGE,
        "linux/amd64",
        [("gcc-14", "gcc-14", "gcc-14"), ("clang-19", "clang-19", "gcc-14")],
        "gcc-14",
        "",
    ),
}


def steps(target):
    """The shell commands that build and run both kinds for each reference."""
    _, _, references, evocc_link, run = TARGETS[target]
    runner = f"{run} " if run else ""
    out = [f"{evocc_link} d1.s -o d1.evocc && {runner}./d1.evocc > d1.evocc.out"]
    for name, compile_, link in references:
        static = " -static" if "-static" in link else ""
        out.append(
            f"{compile_}{static} -std=gnu11 -w d1.c -o d1.{name} && {runner}./d1.{name} > d1.{name}.out"
        )
        out.append(
            f"{compile_} -std=gnu11 -w -O2 -c b.c -o b.{name}.o && {link} a.s b.{name}.o -o abi.{name} "
            f"&& {runner}./abi.{name} > abi.{name}.out 2>&1"
        )
    return out


def evocc_assembly(evocc, target, source, directory, optimization):
    command = [evocc, f"--target={target}", "-std=gnu11", "--emit=asm", *optimization, source]
    done = subprocess.run(command, capture_output=True, text=True, cwd=directory, timeout=900)
    if done.returncode != 0:
        raise SystemExit(f"{target}: EvoCC refused {source}: {done.stderr.strip()[:800]}")
    (directory / source.replace(".c", ".s")).write_text(done.stdout)


def execute(target, directory):
    """Run the steps on the host or in the image; the log of the run."""
    image, platform = TARGETS[target][:2]
    wrapper = "timeout 900 " if image else ""
    lines = ["#!/bin/sh", f"cd {'/work' if image else directory}"]
    lines += [f'{wrapper}sh -c "{step}" || echo "step failed: {step}"' for step in steps(target)]
    script = directory / "steps.sh"
    script.write_text("\n".join(lines) + "\n")
    script.chmod(0o755)
    argv = ["sh", str(script)]
    if image:
        argv = [CONTAINER, "run", "--rm", "--platform", platform, "--network", "none"]
        argv += ["--volume", f"{directory}:/work", image, "/work/steps.sh"]
    done = subprocess.run(argv, capture_output=True, text=True, timeout=3600)
    (directory / "steps.log").write_text(done.stdout + done.stderr)
    return done.stdout + done.stderr


def run_target(args):
    target = args.target
    directory = (Path(args.work) / target).resolve()
    directory.mkdir(parents=True, exist_ok=True)
    opts = Options(args.int_only, args.no_variadic, args.no_long_double, args.complex, args.vector)
    (directory / "d1.c").write_text(layout_source(args.seed, args.layout_count, args.complex, args.vector))
    abi_sources(args.seed, args.abi_count, directory, opts)
    evocc_assembly(args.evocc, target, "d1.c", directory, [])
    evocc_assembly(args.evocc, target, "a.c", directory, [args.evocc_opt] if args.evocc_opt else [])
    log = execute(target, directory)
    failures = []
    for name, _, _ in TARGETS[target][2]:
        primary = name in ("apple-clang", "gcc-14")
        mine, reference = directory / "d1.evocc.out", directory / f"d1.{name}.out"
        bad = None
        line = f"{target} {name}: layout outputs are missing"
        if mine.exists() and reference.exists():
            bad, records, _ = differing(reference, mine)
            line = f"{target} {name}: layout {len(bad)} of {len(records)} records differ"
            if bad:
                line += f" ({' '.join(bad[:30])})"
        names, last = failed_records(directory / f"abi.{name}.out")
        line += f"; abi {last}"
        if names:
            line += f" ({' '.join(names[:30])})"
        print(line if primary else f"info  {line}")
        if primary and (bad is None or bad or names or not last.startswith("failed 0 of")):
            failures.append(name)
    if failures:
        print(f"{target}: differs from {', '.join(failures)}; see {directory}", file=sys.stderr)
        if "step failed" in log:
            print(log[-800:], file=sys.stderr)
    return 1 if failures else 0


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    sub = parser.add_subparsers(dest="verb", required=True)
    layout = sub.add_parser("layout")
    layout.add_argument("seed", type=int)
    layout.add_argument("count", type=int)
    abi = sub.add_parser("abi")
    abi.add_argument("seed", type=int)
    abi.add_argument("count", type=int)
    abi.add_argument("directory")
    compare_ = sub.add_parser("compare")
    compare_.add_argument("reference")
    compare_.add_argument("mine")
    compare_.add_argument("source", nargs="?")
    compare_.add_argument("show", nargs="?", type=int, default=12)
    summary_ = sub.add_parser("summary")
    summary_.add_argument("outputs", nargs="+")
    run = sub.add_parser("run")
    run.add_argument("target", choices=sorted(TARGETS))
    run.add_argument("--evocc", required=True)
    run.add_argument("--work", required=True)
    run.add_argument("--seed", type=int, default=20261101)
    run.add_argument("--layout-count", type=int, default=100)
    run.add_argument("--abi-count", type=int, default=100)
    run.add_argument("--evocc-opt", default="", help="for example -O2")
    run.add_argument("--full", action="store_true", help="accepted; every target runs floats and variadic calls")
    for parser_ in (abi, run):
        parser_.add_argument("--int-only", action="store_true", help="no floating types")
        parser_.add_argument("--no-variadic", action="store_true")
        parser_.add_argument("--no-long-double", action="store_true")
        parser_.add_argument("--complex", action="store_true", help="members of the three _Complex types")
    for parser_ in (layout, abi, run):
        parser_.add_argument("--vector", action="store_true", help="members of GNU vector types")
    layout.add_argument("--complex", action="store_true", help="members of the three _Complex types")
    args = parser.parse_args()
    if args.verb == "layout":
        sys.stdout.write(layout_source(args.seed, args.count, args.complex, args.vector))
    elif args.verb == "abi":
        opts = Options(args.int_only, args.no_variadic, args.no_long_double, args.complex, args.vector)
        abi_sources(args.seed, args.count, args.directory, opts)
    elif args.verb == "compare":
        return 1 if compare(args.reference, args.mine, args.source, args.show) else 0
    elif args.verb == "summary":
        summary(args.outputs)
    else:
        return run_target(args)
    return 0


if __name__ == "__main__":
    sys.exit(main())
