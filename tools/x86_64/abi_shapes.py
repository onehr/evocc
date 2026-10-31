#!/usr/bin/env python3
"""Generate integer call pairs for the SysV cross-compiler test."""

import argparse
import functools
from pathlib import Path


SCALARS = [
    ("bool", "_Bool", ["0", "1"]),
    ("schar", "signed char", ["-128", "-1", "0", "127"]),
    ("uchar", "unsigned char", ["0", "128", "255"]),
    ("short", "short", ["-32768", "-1", "0", "32767"]),
    ("ushort", "unsigned short", ["0", "32768", "65535"]),
    ("int", "int", ["(-2147483647-1)", "-1", "0", "2147483647"]),
    ("uint", "unsigned int", ["0", "2147483648U", "4294967295U"]),
    ("long", "long", ["(-9223372036854775807L-1)", "-1", "0", "9223372036854775807L"]),
    ("ulong", "unsigned long", ["0", "9223372036854775808UL", "18446744073709551615UL"]),
    ("ll", "long long", ["(-9223372036854775807LL-1)", "-1", "9223372036854775807LL"]),
    ("ull", "unsigned long long", ["0", "18446744073709551615ULL"]),
    ("signed_pair", "__int128", ["-((__int128)1<<126)-((__int128)1<<126)", "-1", "0", "(((__int128)1<<126)-1)+((__int128)1<<126)"]),
    ("pair", "unsigned __int128", ["0", "((unsigned __int128)1<<127)", "~(unsigned __int128)0"]),
]


# name: (C record type, initializer, [(member expression, expected value)])
RECORDS = {
    "r1": ("struct { signed char a; }", "{ -5 }", [("a", "-5")]),
    "r3": ("struct { signed char a, b, c; }", "{ 1, -2, 3 }", [("a", "1"), ("b", "-2"), ("c", "3")]),
    "r9": ("struct { signed char t[9]; }", "{ { 1, -2, 3, -4, 5, -6, 7, -8, 9 } }",
           [("t[0]", "1"), ("t[7]", "-8"), ("t[8]", "9")]),
    "r8": ("struct { int a, b; }", "{ -100000, 200000 }", [("a", "-100000"), ("b", "200000")]),
    "r12": ("struct { int a, b, c; }", "{ -100000, 200000, -300000 }",
            [("a", "-100000"), ("b", "200000"), ("c", "-300000")]),
    "r16": ("struct { long a, b; }", "{ 0x1122334455667788L, -0x1122334455667788L }",
            [("a", "0x1122334455667788L"), ("b", "-0x1122334455667788L")]),
    "pad": ("struct { char c; long l; }", "{ 'p', 0x0102030405060708L }",
            [("c", "'p'"), ("l", "0x0102030405060708L")]),
    "mix": ("struct { char c; int i; short s; }", "{ 'm', -123456, -321 }",
            [("c", "'m'"), ("i", "-123456"), ("s", "-321")]),
    "nest": ("struct { struct { int a, b; } in; int c; }", "{ { 40, -50 }, 60 }",
             [("in.a", "40"), ("in.b", "-50"), ("c", "60")]),
    "ptr": ("struct { void *p; long n; }", "{ (void *)0x7000000000001230UL, 99L }",
            [("p", "(void *)0x7000000000001230UL"), ("n", "99L")]),
    "bits": ("struct { unsigned a : 3, b : 5, c : 9, d : 15; }", "{ 5, 21, 300, 12345 }",
             [("a", "5"), ("b", "21"), ("c", "300"), ("d", "12345")]),
    "un": ("union { long l; char c; }", "{ 0x1020304050607080L }", [("l", "0x1020304050607080L")]),
    "empty": ("struct { struct { } e; long x; }", "{ { }, 77L }", [("x", "77L")]),
    "al16": ("struct { long a, b; } __attribute__((aligned(16)))", "{ 0x0badcafe0badcafeL, -7L }",
             [("a", "0x0badcafe0badcafeL"), ("b", "-7L")]),
    "i128": ("struct { unsigned __int128 x; }", "{ (((unsigned __int128)0x0123456789abcdefUL << 64) | 0xfedcba9876543210UL) }",
             [("x", "(((unsigned __int128)0x0123456789abcdefUL << 64) | 0xfedcba9876543210UL)")]),
    # MEMORY: above 16 bytes, or with an unaligned member.
    "m24": ("struct { long a, b, c; }", "{ 11L, -22L, 0x7fffffffffffffffL }",
            [("a", "11L"), ("b", "-22L"), ("c", "0x7fffffffffffffffL")]),
    "m17": ("struct { signed char t[17]; }", "{ { 1, -2, 3, -4, 5, -6, 7, -8, 9, -10, 11, -12, 13, -14, 15, -16, 17 } }",
            [("t[0]", "1"), ("t[8]", "9"), ("t[15]", "-16"), ("t[16]", "17")]),
    "m104": ("struct { long t[13]; }", "{ { 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13 } }",
             [("t[0]", "1"), ("t[6]", "7"), ("t[12]", "13")]),
    "pk": ("struct __attribute__((packed)) { char c; long l; }", "{ 'k', 0x1020304050607080L }",
           [("c", "'k'"), ("l", "0x1020304050607080L")]),
}
MEMORY = {"m24", "m17", "m104", "pk"}
# Byte arrays across the copy lengths: the unrolled moves of eight, four, two
# and one bytes, the largest unrolled copy (64) and the first `rep movsb` (65).
for size in (18, 19, 20, 21, 22, 23, 25, 27, 31, 33, 47, 63, 64, 65, 66, 71, 72, 73, 127, 128, 129):
    values = [(i * 7 + 3) % 251 - 125 for i in range(size)]
    RECORDS[f"b{size}"] = (
        f"struct {{ signed char t[{size}]; }}",
        "{ { " + ", ".join(map(str, values)) + " } }",
        [(f"t[{i}]", str(values[i])) for i in sorted({0, 1, size // 2, size - 2, size - 1})],
    )
    MEMORY.add(f"b{size}")
SRET_CHECKED = ("m24", "m104", "b129")
LEAD = "0x1111111111111111L"
TAIL = "(-0x2222222222222222L)"


def check(name, var, at):
    parts = [f"DIFF({var}.{member}, {value}, {at + i})" for i, (member, value) in enumerate(RECORDS[name][2])]
    return " | ".join(parts)


def header():
    lines = ["#ifndef SHAPES_H", "#define SHAPES_H",
             "#define DIFF(value, expected, bit) ((unsigned long)((value) != (expected)) << (bit))"]
    for name, (ty, init, _) in RECORDS.items():
        lines.append(f"typedef {ty} {name}_t;")
    lines.append("#endif")
    return "\n".join(lines) + "\n"


def long_parameters(count, named):
    return ", ".join(f"long l{i}" if named else "long" for i in range(count))


def functions(prefix):
    """The callee side: checks of a record at each position, and a maker."""
    out = []
    longs = functools.partial(long_parameters, named=True)
    for name in RECORDS:
        t = f"{name}_t"
        for used in (0, 5, 6):
            params = (longs(used) + ", " if used else "") + f"{t} r, long tail"
            sums = " | ".join(f"DIFF(l{i}, {i + 1}L, {40 + i})" for i in range(used))
            lead = f"DIFF(l0, {LEAD}, 0)" if used == 0 else sums
            if used == 0:
                params = f"long l0, {t} r, long tail"
            body = f"{lead} | {check(name, 'r', 1)} | DIFF(tail, {TAIL}, 63)"
            out.append(f"unsigned long {prefix}pass{used}_{name}({params}) {{ return {body}; }}")
        out.append(f"{t} {prefix}make_{name}(void) {{ {t} r = {RECORDS[name][1]}; return r; }}")
        # Stack padding: one eight-byte stack argument before the record.
        out.append(f"unsigned long {prefix}stack_{name}({longs(6)}, long pad, {t} r, long tail) {{ return "
                   f"DIFF(l5, 6L, 40) | DIFF(pad, 99L, 41) | {check(name, 'r', 1)} | DIFF(tail, {TAIL}, 63); }}")
    return out


def declarations_of(prefix):
    out = []
    longs = functools.partial(long_parameters, named=False)
    for name in RECORDS:
        t = f"{name}_t"
        out.append(f"extern unsigned long {prefix}pass0_{name}(long, {t}, long);")
        out.append(f"extern unsigned long {prefix}pass5_{name}({longs(5)}, {t}, long);")
        out.append(f"extern unsigned long {prefix}pass6_{name}({longs(6)}, {t}, long);")
        out.append(f"extern {t} {prefix}make_{name}(void);")
        out.append(f"extern unsigned long {prefix}stack_{name}({longs(6)}, long, {t}, long);")
    return out


def caller(prefix, other):
    """A function per record that calls the other side and returns a mask of disagreements."""
    out = []
    for name in RECORDS:
        t = f"{name}_t"
        init = RECORDS[name][1]
        out.append(f"unsigned long {prefix}through_{name}(void) {{ {t} r = {init}; unsigned long d = "
                   f"{other}pass0_{name}({LEAD}, r, {TAIL}); "
                   f"d |= {other}pass5_{name}(1L, 2L, 3L, 4L, 5L, r, {TAIL}); "
                   f"d |= {other}pass6_{name}(1L, 2L, 3L, 4L, 5L, 6L, r, {TAIL}); "
                   f"d |= {other}stack_{name}(1L, 2L, 3L, 4L, 5L, 6L, 99L, r, {TAIL}); "
                   f"{t} s = {other}make_{name}(); return d | ({check(name, 's', 20)}); }}")
    return out


MANY = ["r3", "r16", "m24", "r12", "pad", "m17", "r8", "al16"]


def many(prefix, other):
    """One call with eight records of both classes: registers run out in the middle of the list."""
    params = ", ".join(f"{n}_t a{i}" for i, n in enumerate(MANY)) + ", long tail"
    checks = " | ".join(check(n, f"a{i}", 4 * i) for i, n in enumerate(MANY))
    values = ", ".join(f"v{i}" for i in range(len(MANY)))
    inits = " ".join(f"{n}_t v{i} = {RECORDS[n][1]};" for i, n in enumerate(MANY))
    return [f"unsigned long {prefix}many({params}) {{ return {checks} | DIFF(tail, {TAIL}, 63); }}",
            f"unsigned long {prefix}through_many(void) {{ {inits} return {other}many({values}, {TAIL}); }}"]


def many_declaration(prefix):
    return [f"extern unsigned long {prefix}many({', '.join(f'{n}_t' for n in MANY)}, long);"]


def sret_checks():
    """The callee of a MEMORY result returns the address of the result in %rax: an assembly caller sees it."""
    out = ["char sret_buffer[256];"]
    for name in SRET_CHECKED:
        out += [f'__asm__(".text\\n.globl sret_rax_{name}\\nsret_rax_{name}:\\n\\tsubq $8, %rsp\\n'
                f'\\tleaq sret_buffer(%rip), %rdi\\n\\tcall ev_make_{name}@PLT\\n'
                f'\\tleaq sret_buffer(%rip), %rcx\\n\\txorl %edx, %edx\\n\\tcmpq %rcx, %rax\\n'
                f'\\tsetne %dl\\n\\tmovl %edx, %eax\\n\\taddq $8, %rsp\\n\\tret\\n");',
                f"extern int sret_rax_{name}(void);"]
    return out


def sources():
    subject, reference, declarations, checks = [], [], [], []
    for name, ty, values in SCALARS:
        subject += [f"{ty} ev_{name}({ty} x) {{ return x; }}",
                    f"extern {ty} ref_{name}({ty});",
                    f"int through_{name}(void) {{"]
        reference += [f"{ty} ref_{name}({ty} x) {{ return x; }}"]
        declarations += [f"extern {ty} ev_{name}({ty});", f"extern int through_{name}(void);"]
        for value in values:
            subject += [f"if (ref_{name}(({ty})({value})) != ({ty})({value})) return 1;"]
            checks += [f'if (ev_{name}(({ty})({value})) != ({ty})({value})) {{ puts("FAIL return {name} {value}"); failed=1; }}']
        subject += ["return 0; }"]
        checks += [f'if (through_{name}()) {{ puts("FAIL argument {name}"); failed=1; }}']
    for count in range(1, 13):
        params = ",".join(f"long a{i}" for i in range(count))
        values = ",".join(str(i - 9) for i in range(count))
        expression = "+".join(f"a{i}*{i+1}" for i in range(count))
        expected = sum((i - 9) * (i + 1) for i in range(count))
        subject += [f"long ev_args{count}({params}) {{ return {expression}; }}",
                    f"extern long ref_args{count}({params});",
                    f"int through_args{count}(void) {{ return ref_args{count}({values})!={expected}; }}"]
        reference += [f"long ref_args{count}({params}) {{ return {expression}; }}"]
        declarations += [f"extern long ev_args{count}({params});", f"extern int through_args{count}(void);"]
        checks += [f'if(ev_args{count}({values})!={expected} || through_args{count}()) {{ puts("FAIL arity {count}"); failed=1; }}']
    for count in range(0, 8):
        params = ",".join([*(f"long a{i}" for i in range(count)), "unsigned __int128 pair"])
        wide = "(((unsigned __int128)0xfedcba9876543210UL<<64)|0x123456789abcdefUL)"
        values = ",".join([*(str(i + 1) for i in range(count)), wide])
        expression = "+".join(["pair", *(f"a{i}" for i in range(count))])
        expected = f"({wide}+{sum(range(1, count + 1))})"
        subject += [f"unsigned __int128 ev_pair{count}({params}) {{ return {expression}; }}",
                    f"extern unsigned __int128 ref_pair{count}({params});",
                    f"int through_pair{count}(void) {{ return ref_pair{count}({values})!={expected}; }}"]
        reference += [f"unsigned __int128 ref_pair{count}({params}) {{ return {expression}; }}"]
        declarations += [f"extern unsigned __int128 ev_pair{count}({params});", f"extern int through_pair{count}(void);"]
        checks += [f'if(ev_pair{count}({values})!={expected} || through_pair{count}()) {{ puts("FAIL pair position {count}"); failed=1; }}']
    subject += ["long *ev_ptr(long *p) { return p; }", "extern long *ref_ptr(long *);",
                "int through_ptr(void) { long x=11; return ref_ptr(&x)!=&x; }",
                "typedef long (*fn)(long); fn ev_fn(fn f) { return f; }",
                "extern fn ref_fn(fn); static long add(long x) { return x+3; }",
                "int through_fn(void) { return ref_fn(add)(11)!=14; }"]
    reference += ["long *ref_ptr(long *p) { return p; }", "typedef long (*fn)(long); fn ref_fn(fn f) { return f; }"]
    declarations += ["extern long *ev_ptr(long *); extern int through_ptr(void);",
                     "typedef long (*fn)(long); extern fn ev_fn(fn); extern int through_fn(void);",
                     "static long add(long x) { return x+7; }"]
    checks += ['long x=41; if(ev_ptr(&x)!=&x || through_ptr()) { puts("FAIL pointer"); failed=1; }',
               'if(ev_fn(add)(11)!=18 || through_fn()) { puts("FAIL function pointer"); failed=1; }']
    subject = ['#include "shapes.h"', *declarations_of("ref_"), *many_declaration("ref_"), *subject,
               *functions("ev_"), *caller("ev_", "ref_"), *many("ev_", "ref_")]
    reference = ['#include "shapes.h"', *reference, *functions("ref_"), *many("ref_", "ref_")[:1]]
    declarations = ['#include "shapes.h"', *declarations, *declarations_of("ev_"), *declarations_of("ref_"),
                    *many_declaration("ev_"), "extern unsigned long ev_through_many(void);", *sret_checks()]
    declarations += many("drv_", "ev_")[1:]
    checks += ['if (ev_through_many()) { puts("FAIL EvoCC caller many"); failed=1; }',
               'if (drv_through_many()) { puts("FAIL EvoCC callee many"); failed=1; }']
    checks += [f'if (sret_rax_{n}()) {{ puts("FAIL sret rax {n}"); failed=1; }}' for n in SRET_CHECKED]
    for name in RECORDS:
        declarations.append(f"extern unsigned long ev_through_{name}(void);")
        checks += [f'if (ev_through_{name}()) {{ puts("FAIL EvoCC caller {name}"); failed=1; }}',
                   f'if (drv_through_{name}()) {{ puts("FAIL EvoCC callee {name}"); failed=1; }}']
    driver = ["#include <stdio.h>", *declarations, *caller("drv_", "ev_"), "int main(void) { int failed=0;", *checks,
              f'printf("checks={len(checks)} failed=%d\\n",failed); return failed; }}']
    return {"shapes.h": header(), "subject.c": "\n".join(subject) + "\n", "reference.c": "\n".join(reference) + "\n",
            "driver.c": "\n".join(driver) + "\n"}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    for name, text in sources().items():
        (args.output / name).write_text(text)
