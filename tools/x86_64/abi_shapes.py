#!/usr/bin/env python3
"""Generate call pairs for the SysV cross-compiler test: integer shapes, with
--sse the floating-point and mixed ones, and with --x87 the shapes of `long
double` and of the three _Complex types."""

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
FLOATING = [
    ("float", "float", ["0.0f", "-1.5f", "3.25f", "16777216.0f"]),
    ("double", "double", ["0.0", "-1.5", "3.141592653589793", "1e300"]),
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
# SSE and mixed classes: an eightbyte of floats goes to an SSE register, and an
# eightbyte that holds an integer member goes to a general register.
SSE_RECORDS = {
    "sd1": ("struct { double d; }", "{ 1.25 }", [("d", "1.25")]),
    "sf1": ("struct { float f; }", "{ 2.5f }", [("f", "2.5f")]),
    "sf2": ("struct { float a, b; }", "{ 3.5f, -4.5f }", [("a", "3.5f"), ("b", "-4.5f")]),
    "sf3": ("struct { float a, b, c; }", "{ 1.5f, 2.5f, 3.5f }", [("a", "1.5f"), ("b", "2.5f"), ("c", "3.5f")]),
    "sf4": ("struct { float a, b, c, d; }", "{ 1.5f, 2.5f, 3.5f, 4.5f }",
            [("a", "1.5f"), ("b", "2.5f"), ("c", "3.5f"), ("d", "4.5f")]),
    "sd2": ("struct { double a, b; }", "{ 5.5, -6.5 }", [("a", "5.5"), ("b", "-6.5")]),
    "sdl": ("struct { double d; long l; }", "{ 7.5, -8L }", [("d", "7.5"), ("l", "-8L")]),
    "sld": ("struct { long l; double d; }", "{ 9L, -10.5 }", [("l", "9L"), ("d", "-10.5")]),
    "sfi": ("struct { float f; int i; }", "{ 1.25f, -3 }", [("f", "1.25f"), ("i", "-3")]),
    "sfd": ("struct { float f; double d; }", "{ 2.25f, 3.75 }", [("f", "2.25f"), ("d", "3.75")]),
    "sdf": ("struct { double d; float f; }", "{ 4.75, 5.25f }", [("d", "4.75"), ("f", "5.25f")]),
    "sun": ("union { double d; long l; }", "{ 6.125 }", [("d", "6.125")]),
    "suf": ("union { float f; double d; }", "{ 7.625f }", [("f", "7.625f")]),
    "snest": ("struct { struct { float a, b; } in; double d; }", "{ { 1.5f, 2.5f }, 3.5 }",
              [("in.a", "1.5f"), ("in.b", "2.5f"), ("d", "3.5")]),
    "sarr": ("struct { float t[3]; }", "{ { 1.5f, 2.5f, 3.5f } }", [("t[0]", "1.5f"), ("t[1]", "2.5f"), ("t[2]", "3.5f")]),
    "sdarr": ("struct { double t[2]; }", "{ { 1.5, 2.5 } }", [("t[0]", "1.5"), ("t[1]", "2.5")]),
    "sbit": ("struct { float f; int b : 5; }", "{ 1.75f, -7 }", [("f", "1.75f"), ("b", "-7")]),
    "sempty": ("struct { struct { } e; double d; }", "{ { }, 8.5 }", [("d", "8.5")]),
    "sal16": ("struct { double a, b; } __attribute__((aligned(16)))", "{ 1.5, 2.5 }", [("a", "1.5"), ("b", "2.5")]),
    # An unnamed zero-width bit-field. GCC 14 ignores it in a struct, and in a
    # union it makes the first eightbyte of the union INTEGER. Clang 19 ignores it.
    "szu": ("union { float f; int : 0; }", "{ 2.75f }", [("f", "2.75f")]),
    "szw": ("union { double a[2]; long long : 0; }", "{ { 1.5, 2.5 } }", [("a[0]", "1.5"), ("a[1]", "2.5")]),
    "szn": ("struct { double a; union { float f; int : 0; } u; }", "{ 3.5, { 4.25f } }",
            [("a", "3.5"), ("u.f", "4.25f")]),
    "szs": ("struct { float f; int : 0; }", "{ 5.75f }", [("f", "5.75f")]),
    "sm24": ("struct { double t[3]; }", "{ { 1.5, 2.5, 3.5 } }", [("t[0]", "1.5"), ("t[1]", "2.5"), ("t[2]", "3.5")]),
    "sm20": ("struct { float t[5]; }", "{ { 1.5f, 2.5f, 3.5f, 4.5f, 5.5f } }", [("t[0]", "1.5f"), ("t[4]", "5.5f")]),
}
# The x87 and complex classes. A `long double` is X87 and X87UP: memory as an
# argument, `%st(0)` as a result. A record of exactly one is `x87`, and so is a
# union of one or of two. A bare `_Complex long double` returns in `%st(0)` and
# `%st(1)`, and the record that holds one is memory. `_Complex float` is one SSE
# eightbyte and `_Complex double` two.
X87_SCALARS = [
    ("ldouble", "long double", ["0.0L", "-1.5L", "3.14159265358979323846264338327950288L", "1e4000L"]),
    ("cfloat", "float _Complex", ["__builtin_complex(1.5f, -2.5f)", "__builtin_complex(0.0f, 16777216.0f)"]),
    ("cdouble", "double _Complex", ["__builtin_complex(1.5, -2.5)", "__builtin_complex(1e300, -0.0)"]),
    ("cldouble", "long double _Complex",
     ["__builtin_complex(1.5L, -2.5L)", "__builtin_complex(1e4000L, 3.14159265358979323846264338327950288L)"]),
]
X87_RECORDS = {
    "xld": ("struct { long double x; }", "{ 1.5L }", [("x", "1.5L")]),
    "xarr": ("struct { long double t[1]; }", "{ { -2.5L } }", [("t[0]", "-2.5L")]),
    "xnest": ("struct { struct { long double x; } in; }", "{ { 3.25L } }", [("in.x", "3.25L")]),
    "xun": ("union { long double x; }", "{ 4.5L }", [("x", "4.5L")]),
    "xun2": ("union { long double x; long double y; }", "{ 5.5L }", [("x", "5.5L")]),
    "xemp": ("struct { long double x; struct { } e; }", "{ 6.5L }", [("x", "6.5L")]),
    "xpk1": ("struct __attribute__((packed)) { long double x; }", "{ 7.5L }", [("x", "7.5L")]),
    "xld2": ("struct { long double a, b; }", "{ 1.25L, -2.75L }", [("a", "1.25L"), ("b", "-2.75L")]),
    "xldi": ("struct { long double x; int i; }", "{ 8.5L, -9 }", [("x", "8.5L"), ("i", "-9")]),
    "xild": ("struct { int i; long double x; }", "{ 10, -11.5L }", [("i", "10"), ("x", "-11.5L")]),
    "xund": ("union { long double x; double d; }", "{ 12.5L }", [("x", "12.5L")]),
    "xunl": ("union { long double x; long l; }", "{ 13.5L }", [("x", "13.5L")]),
    "xsb": ("struct { long double x; } __attribute__((aligned(32)))", "{ 14.5L }", [("x", "14.5L")]),
    "xpk": ("struct __attribute__((packed)) { char c; long double x; }", "{ 'p', 15.5L }",
            [("c", "'p'"), ("x", "15.5L")]),
    "xcf": ("struct { float _Complex z; }", "{ __builtin_complex(1.5f, -2.5f) }", [("z", "__builtin_complex(1.5f, -2.5f)")]),
    "xcd": ("struct { double _Complex z; }", "{ __builtin_complex(3.5, -4.5) }", [("z", "__builtin_complex(3.5, -4.5)")]),
    "xcl": ("struct { long double _Complex z; }", "{ __builtin_complex(5.5L, -6.5L) }",
            [("z", "__builtin_complex(5.5L, -6.5L)")]),
    "xcfi": ("struct { float _Complex z; int i; }", "{ __builtin_complex(1.25f, 2.25f), -7 }",
             [("z", "__builtin_complex(1.25f, 2.25f)"), ("i", "-7")]),
    "xcdl": ("struct { double _Complex z; long l; }", "{ __builtin_complex(1.25, 2.25), -8L }",
             [("z", "__builtin_complex(1.25, 2.25)"), ("l", "-8L")]),
    "xcc": ("struct { float _Complex a; double _Complex b; }", "{ __builtin_complex(1.5f, 2.5f), __builtin_complex(3.5, 4.5) }",
            [("a", "__builtin_complex(1.5f, 2.5f)"), ("b", "__builtin_complex(3.5, 4.5)")]),
}
X87_SSE_NAMES = ["xcf", "xcd", "xcfi", "xcdl"]
X87_SRET = ["xld2", "xsb", "xpk", "xcl"]
# Records of the three classes in one call: the SSE registers and the stack mix.
MANY_X87 = ["xld", "xcd", "xcl", "xld2", "xcf", "xund", "sd2", "xcdl", "xarr", "xcc"]
SSE_NAMES_ALL = ["sd1", "sf1", "sf2", "sf3", "sf4", "sd2", "sdl", "sld", "sfi", "sfd", "sdf", "sun", "suf",
             "snest", "sarr", "sdarr", "sbit", "sempty", "sal16", "szu", "szw", "szn", "szs", "sm24", "sm20", "r16", "pad", "m24"]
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
SRET_CHECKED = ["m24", "m104", "b129"]
SSE_NAMES = []
# Records whose class GCC 14 and Clang 19 give differently.
GCC_ONLY = {"szu", "szw", "szn"}


def enable_sse():
    """Add the floating-point and mixed shapes to the integer ones."""
    RECORDS.update(SSE_RECORDS)
    MEMORY.update({"sm24", "sm20"})
    SRET_CHECKED.extend(["sm24", "sm20"])
    SSE_NAMES.extend(SSE_NAMES_ALL)
    SCALARS.extend(FLOATING)
def enable_x87():
    """Add the shapes of `long double` and of the _Complex types; they need `enable_sse`."""
    RECORDS.update(X87_RECORDS)
    MEMORY.update({"xld2", "xund", "xunl", "xsb", "xpk", "xcl"})
    SRET_CHECKED.extend(X87_SRET)
    SSE_NAMES.extend(X87_SSE_NAMES)
    SCALARS.extend(X87_SCALARS)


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
        if name in SSE_NAMES:
            out += sse_functions(prefix, name, t)
        # Stack padding: one eight-byte stack argument before the record.
        out.append(f"unsigned long {prefix}stack_{name}({longs(6)}, long pad, {t} r, long tail) {{ return "
                   f"DIFF(l5, 6L, 40) | DIFF(pad, 99L, 41) | {check(name, 'r', 1)} | DIFF(tail, {TAIL}, 63); }}")
    return out


def doubles(count, named):
    return ", ".join(f"double d{i}" if named else "double" for i in range(count))


def sse_functions(prefix, name, t):
    """The SSE positions of a record: 0, 7 and 8 doubles ahead of it, and six longs
    ahead of it with a double behind, which must still take `xmm0`."""
    out = []
    for used in (0, 7, 8):
        params = (doubles(used, True) + ", " if used else "") + f"{t} r, long tail"
        sums = " | ".join(f"DIFF(d{i}, {i}.5, {40 + i})" for i in range(used)) or "0UL"
        out.append(f"unsigned long {prefix}dpass{used}_{name}({params}) {{ return {sums} | "
                   f"{check(name, 'r', 1)} | DIFF(tail, {TAIL}, 63); }}")
    out.append(f"unsigned long {prefix}lpass6_{name}({long_parameters(6, True)}, {t} r, double tail) {{ return "
               f"DIFF(l5, 6L, 40) | {check(name, 'r', 1)} | DIFF(tail, 9.75, 63); }}")
    return out


def sse_declarations(prefix, name, t):
    out = [f"extern unsigned long {prefix}dpass0_{name}({t}, long);"]
    for used in (7, 8):
        out.append(f"extern unsigned long {prefix}dpass{used}_{name}({doubles(used, False)}, {t}, long);")
    out.append(f"extern unsigned long {prefix}lpass6_{name}({long_parameters(6, False)}, {t}, double);")
    return out


def double_values(count):
    return ", ".join(f"{i}.5" for i in range(count))


def sse_calls(other, name, t):
    return (f"d |= {other}dpass0_{name}(r, {TAIL}); "
            f"d |= {other}dpass7_{name}({double_values(7)}, r, {TAIL}); "
            f"d |= {other}dpass8_{name}({double_values(8)}, r, {TAIL}); "
            f"d |= {other}lpass6_{name}(1L, 2L, 3L, 4L, 5L, 6L, r, 9.75); ")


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
        if name in SSE_NAMES:
            out += sse_declarations(prefix, name, t)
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
                   + (sse_calls(other, name, t) if name in SSE_NAMES else "") +
                   f"{t} s = {other}make_{name}(); return d | ({check(name, 's', 20)}); }}")
    return out


MANY = ["r3", "r16", "m24", "r12", "pad", "m17", "r8", "al16"]
# Floating-point records: the eight SSE registers run out in the middle, one
# record needs two of them, and one that does not fit goes to the stack whole.
MANY_SSE = ["sd2", "sf3", "sdl", "sld", "sm24", "sf4", "sd1", "sfd", "sal16", "sf2"]


def many(prefix, other, names=MANY, suffix=""):
    """One call with records of both classes: registers run out in the middle of the list."""
    params = ", ".join(f"{n}_t a{i}" for i, n in enumerate(names)) + ", long tail"
    checks = " | ".join(check(n, f"a{i}", 4 * i) for i, n in enumerate(names))
    values = ", ".join(f"v{i}" for i in range(len(names)))
    inits = " ".join(f"{n}_t v{i} = {RECORDS[n][1]};" for i, n in enumerate(names))
    return [f"unsigned long {prefix}many{suffix}({params}) {{ return {checks} | DIFF(tail, {TAIL}, 63); }}",
            f"unsigned long {prefix}through_many{suffix}(void) {{ {inits} return {other}many{suffix}({values}, {TAIL}); }}"]


def many_declaration(prefix, names=MANY, suffix=""):
    return [f"extern unsigned long {prefix}many{suffix}({', '.join(f'{n}_t' for n in names)}, long);"]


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


def sources(sse=False, x87=False):
    sse = sse or x87
    if sse:
        enable_sse()
    if x87:
        enable_x87()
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
    for count in range(1, 12) if sse else ():
        params = ",".join(f"double a{i}" for i in range(count))
        values = ",".join(f"{i}.5" for i in range(count))
        expression = "+".join(f"a{i}*{i + 1}" for i in range(count))
        expected = sum((i + 0.5) * (i + 1) for i in range(count))
        subject += [f"double ev_dargs{count}({params}) {{ return {expression}; }}",
                    f"extern double ref_dargs{count}({params});",
                    f"int through_dargs{count}(void) {{ return ref_dargs{count}({values})!={expected}; }}"]
        reference += [f"double ref_dargs{count}({params}) {{ return {expression}; }}"]
        declarations += [f"extern double ev_dargs{count}({params});", f"extern int through_dargs{count}(void);"]
        checks += [f'if(ev_dargs{count}({values})!={expected} || through_dargs{count}()) '
                   f'{{ puts("FAIL double arity {count}"); failed=1; }}']
    # Alternate long, double and float: each bank counts apart and the stack takes the rest.
    for count in range(1, 15) if sse else ():
        kinds = ["long", "double", "float"]
        params = ",".join(f"{kinds[i % 3]} a{i}" for i in range(count))
        values = ",".join({"long": f"{i + 1}L", "double": f"{i}.5", "float": f"{i}.25f"}[kinds[i % 3]] for i in range(count))
        expression = "+".join(f"a{i}*{i + 1}" for i in range(count))
        expected = sum((i + 1 if i % 3 == 0 else i + (0.5 if i % 3 == 1 else 0.25)) * (i + 1) for i in range(count))
        subject += [f"double ev_margs{count}({params}) {{ return {expression}; }}",
                    f"extern double ref_margs{count}({params});",
                    f"int through_margs{count}(void) {{ return ref_margs{count}({values})!={expected}; }}"]
        reference += [f"double ref_margs{count}({params}) {{ return {expression}; }}"]
        declarations += [f"extern double ev_margs{count}({params});", f"extern int through_margs{count}(void);"]
        checks += [f'if(ev_margs{count}({values})!={expected} || through_margs{count}()) '
                   f'{{ puts("FAIL mixed arity {count}"); failed=1; }}']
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
    # The lists of `many`: the integer one, and the floating-point one with `sse`.
    lists = [{}, {"names": MANY_SSE, "suffix": "_sse"}][: 2 if sse or x87 else 1]
    if x87:
        lists.append({"names": MANY_X87, "suffix": "_x87"})
    subject = ['#include "shapes.h"', *declarations_of("ref_"),
               *[line for kw in lists for line in many_declaration("ref_", **kw)], *subject,
               *functions("ev_"), *caller("ev_", "ref_"),
               *[line for kw in lists for line in many("ev_", "ref_", **kw)]]
    reference = ['#include "shapes.h"', *reference, *functions("ref_"),
                 *[many("ref_", "ref_", **kw)[0] for kw in lists]]
    declarations = ['#include "shapes.h"', *declarations, *declarations_of("ev_"), *declarations_of("ref_"),
                    *[line for kw in lists for line in many_declaration("ev_", **kw)],
                    *[f"extern unsigned long ev_through_many{kw.get('suffix', '')}(void);" for kw in lists],
                    *sret_checks()]
    declarations += [line for kw in lists for line in many("drv_", "ev_", **kw)[1:]]
    for kw in lists:
        label = "many sse" if kw else "many"
        suffix = kw.get("suffix", "")
        checks += [f'if (ev_through_many{suffix}()) {{ puts("FAIL EvoCC caller {label}"); failed=1; }}',
                   f'if (drv_through_many{suffix}()) {{ puts("FAIL EvoCC callee {label}"); failed=1; }}']
    checks += [f'if (sret_rax_{n}()) {{ puts("FAIL sret rax {n}"); failed=1; }}' for n in SRET_CHECKED]
    for name in RECORDS:
        declarations.append(f"extern unsigned long ev_through_{name}(void);")
        lines = [f'if (ev_through_{name}()) {{ puts("FAIL EvoCC caller {name}"); failed=1; }}',
                 f'if (drv_through_{name}()) {{ puts("FAIL EvoCC callee {name}"); failed=1; }}']
        # GCC 14 decides where Clang 19 differs.
        checks += ["#ifndef __clang__", *lines, "#endif"] if name in GCC_ONLY and sse else lines
    driver = ["#include <stdio.h>", *declarations, *caller("drv_", "ev_"), "int main(void) { int failed=0;", *checks,
              f'printf("checks={sum(not c.startswith("#") for c in checks)} failed=%d\\n",failed); return failed; }}']
    return {"shapes.h": header(), "subject.c": "\n".join(subject) + "\n", "reference.c": "\n".join(reference) + "\n",
            "driver.c": "\n".join(driver) + "\n"}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--sse", action="store_true", help="add floating-point and mixed shapes")
    parser.add_argument("--x87", action="store_true", help="add long double and _Complex shapes; implies --sse")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    for name, text in sources(args.sse, args.x87).items():
        (args.output / name).write_text(text)
