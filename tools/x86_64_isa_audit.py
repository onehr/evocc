#!/usr/bin/env python3
"""Audit x86-64 objects against the baseline instruction set.

Rosetta advertises AVX2, BMI2 and FMA and executes an AVX2 instruction, and
LZCNT and TZCNT decode as BSR and BSF on an older CPU. Only a static check and
a run under `qemu-x86_64 -cpu qemu64` find an instruction above the baseline
(x86-64 with SSE2; docs/design/x86-64-linux.md, Section 5.6).

  x86_64_isa_audit.py objects PATH... [--out REPORT]
  x86_64_isa_audit.py units COMMANDS [--out REPORT] [--limit SECONDS]

The modes, the command file and the report are those of tools/riscv64/audit.py,
whose helpers this tool reuses. The tool decodes each object with
`objdump -d --no-show-raw-insn`. An object passes when it is an x86-64 object,
every mnemonic is in the allowlist and nothing is undecodable. An object file
does not say which instructions came from the template of a user `asm`, so the
audit reads them like the rest: an instruction of a template above the
baseline is an offense of its object. The producer of
an EvoCC object is the line "EvoCC VERSION TARGET" of .comment. The exit status
is 0 when no object has an offense, no object has another producer than EvoCC
and no command failed.
"""

from __future__ import annotations

import argparse
import collections
import importlib.util
import json
from pathlib import Path
import re
import sys

HERE = Path(__file__).resolve().parent
SCHEMA = "evocc-x86_64-audit-v1"
OBJDUMP = ["objdump", "-d", "--no-show-raw-insn"]
OFFENSES_KEPT = 20


def load(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


base = load("riscv64_audit", HERE / "riscv64" / "audit.py")

PREFIXES = frozenset("lock rep repz repnz repe repne notrack bnd data16 addr32 cs ds es fs gs ss".split())
#: The mnemonics that GNU objdump prints for the baseline: the integer set of
#: AMD64, SSE2 and the x87 forms of a `long double`. Whatever else decodes
#: (VEX, BMI, LZCNT, POPCNT, SSE3 and later such as `fisttp`, CMPXCHG16B) is an
#: offense.
ALLOWED = frozenset("""
mov movb movw movl movabs lea push pop pushf popf leave ret call jmp nop nopw nopl xchg cltq cltd cqto cwtl cwtd cbtw
add adc sub sbb inc dec neg not mul imul div idiv and or xor test cmp shl sal shr sar rol ror rcl rcr shld shrd
bt bts btr btc bsf bsr bswap xadd cmpxchg cmpxchg8b cmc clc stc cld std lahf sahf
ud1 ud1l ud2 hlt int3 syscall rdtsc cpuid endbr64 lfence mfence sfence pause prefetcht0 prefetcht1 prefetcht2 prefetchnta
movs stos lods scas cmps movsb movsw movsl movsq stosb stosw stosl stosq lodsb lodsw lodsl lodsq
scasb scasw scasl scasq cmpsb cmpsw cmpsl cmpsq movslq movnti ldmxcsr stmxcsr
movss movsd movaps movups movapd movupd movdqa movdqu movd movq movhps movlps movhpd movlpd movmskps movmskpd
pmovmskb movntdq movntps movntpd addss addsd addps addpd subss subsd subps subpd mulss mulsd mulps mulpd
divss divsd divps divpd sqrtss sqrtsd sqrtps sqrtpd minss minsd minps minpd maxss maxsd maxps maxpd rcpss rsqrtss
comiss comisd ucomiss ucomisd cvtss2sd cvtsd2ss cvtdq2pd cvtdq2ps cvtpd2dq cvtpd2ps cvtps2dq cvtps2pd
cvttpd2dq cvttps2dq cvtsi2ss cvtsi2sd cvtsi2ssl cvtsi2sdl cvtsi2ssq cvtsi2sdq cvttss2si cvttsd2si cvtss2si cvtsd2si
andps andpd andnps andnpd orps orpd xorps xorpd pxor pand pandn por shufps shufpd pshufd pshuflw pshufhw
unpcklps unpckhps unpcklpd unpckhpd pextrw pinsrw psadbw pmuludq pmaddwd pmullw pmulhw pmulhuw
fldt flds fldl fldz fld1 fstp fstpt fstps fstpl fildl fildll fistpl fistpll fadds faddp fsubrp fmulp fdivrp fdivp
fucomip fcomip fnstcw fldcw
""".split())
ALLOWED_PATTERNS = (
    re.compile(r"^(j|set|cmov)(a|ae|b|be|c|e|g|ge|l|le|na|nae|nb|nbe|nc|ne|ng|nge|nl|nle|no|np|ns|nz|o|p|pe|po|s|z)$"),
    re.compile(r"^mov[sz][bw][wlq]$"),
    re.compile(r"^cmp(eq|lt|le|unord|neq|nlt|nle|ord)(ss|sd|ps|pd)$"),
    re.compile(r"^p(add|sub)(b|w|d|q|sb|sw|usb|usw)$|^pcmp(eq|gt)[bwd]$|^p(max|min)(sw|ub)$|^pavg[bw]$"),
    re.compile(r"^ps(ll|rl)(w|d|q|dq)$|^psra[wd]$|^punpck[lh](bw|wd|dq|qdq)$|^packss(wb|dw)$|^packuswb$"),
)
LINE = re.compile(r"^\s*(?P<address>[0-9a-f]+):\t(?P<text>.+)$")


def allowed(mnemonic: str) -> bool:
    return mnemonic in ALLOWED or any(pattern.match(mnemonic) for pattern in ALLOWED_PATTERNS)


def mnemonics(listing: str) -> list[tuple[str, str]]:
    """(address, mnemonic) of each instruction of a listing, prefixes skipped."""
    found = []
    for line in listing.splitlines():
        match = LINE.match(line)
        if not match:
            continue
        words = match["text"].split()
        while len(words) > 1 and words[0] in PREFIXES:
            words = words[1:]
        found.append((match["address"], words[0]))
    return found


def audit_file(path: Path) -> dict:
    """The audit row of one object file."""
    instructions = mnemonics(base.tool([*OBJDUMP, str(path)]))
    offenses = [f"{address}: {name}" for address, name in instructions if not allowed(name)]
    machine = [line for line in base.tool(["readelf", "-h", str(path)]).splitlines() if "Machine:" in line]
    if not machine or "X86-64" not in machine[0]:
        offenses.append(f"machine: {machine[0].strip() if machine else 'none'}")
    try:
        who, lines = base.producer(base.tool(["readelf", "-p", ".comment", str(path)]))
    except RuntimeError:
        who, lines = "unknown", []
    return {"path": str(path), "instruction_count": len(instructions), "offense_count": len(offenses),
            "offenses": offenses[:OFFENSES_KEPT], "producer": who, "comment": lines,
            "mnemonics": dict(collections.Counter(name for _, name in instructions))}


def totals(rows: list[dict], failed: list[dict]) -> dict:
    producers = collections.Counter(row["producer"] for row in rows)
    distinct = {name for row in rows for name in row["mnemonics"]}
    return {
        "objects": len(rows),
        "instructions": sum(row["instruction_count"] for row in rows),
        "distinct_mnemonics": len(distinct),
        "objects_with_offenses": sum(1 for row in rows if row["offense_count"]),
        "offenses": sum(row["offense_count"] for row in rows),
        "producers": dict(sorted(producers.items())),
        "failed_commands": len(failed),
        "identical_to_build": sum(1 for row in rows if row.get("identical_to_build") is True),
        "different_from_build": sum(1 for row in rows if row.get("identical_to_build") is False),
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("mode", choices=("objects", "units"))
    parser.add_argument("paths", nargs="+", help="object paths, or the commands file of units")
    parser.add_argument("--out", type=Path)
    parser.add_argument("--limit", type=float, default=600.0, help="seconds for one compile command")
    args = parser.parse_args(argv)
    failed: list[dict] = []
    if args.mode == "units":
        objects, failed = base.run_units(json.loads(Path(args.paths[0]).read_text()), args.limit)
    else:
        objects = [(path, {}) for path in base.find_objects(args.paths)]
    rows = []
    for path, command in objects:
        row = audit_file(path)
        row["source"] = command.get("source")
        built = command.get("compare")
        row["identical_to_build"] = (base.sha256_file(path) == base.sha256_file(Path(built))
                                     if built and Path(built).is_file() else None)
        rows.append(row)
    report = {"schema": SCHEMA, "totals": totals(rows, failed), "objects": rows, "failed_commands": failed}
    text = json.dumps(report, indent=1)
    if args.out:
        args.out.write_text(text + "\n")
    else:
        print(text)
    summary = report["totals"]
    print(f"audit: {summary['objects']} objects, {summary['instructions']} instructions, "
          f"{summary['offenses']} offenses, producers {summary['producers']}, "
          f"{summary['failed_commands']} failed commands", file=sys.stderr)
    clean = (summary["offenses"] == 0 and summary["failed_commands"] == 0
             and set(summary["producers"]) <= {"evocc"})
    return 0 if clean else 1


if __name__ == "__main__":
    sys.exit(main())
