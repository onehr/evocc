#!/usr/bin/env python3
"""Generate integer call pairs for the SysV cross-compiler test."""

import argparse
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
    for count in range(1, 5):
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
    driver = ["#include <stdio.h>", *declarations, "int main(void) { int failed=0;", *checks,
              f'printf("checks={len(checks)} failed=%d\\n",failed); return failed; }}']
    return {"subject.c": "\n".join(subject) + "\n", "reference.c": "\n".join(reference) + "\n",
            "driver.c": "\n".join(driver) + "\n"}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    for name, text in sources().items():
        (args.output / name).write_text(text)
