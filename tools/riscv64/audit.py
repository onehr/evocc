#!/usr/bin/env python3
"""Audit RISC-V64 objects against the baseline instruction set.

The lane (lane.py) audits the units of one test case. This tool audits the
objects of a corpus build: it decodes each object, applies the same rules, and
names the producer of the object from its .comment section, so that a receipt
can say that every counted object came from EvoCC and from nothing else.

  audit.py objects PATH... [--out REPORT]
  audit.py units COMMANDS [--out REPORT] [--limit SECONDS]

PATH is an object file or a directory searched for *.o. COMMANDS is a JSON
list of compile commands, each {cwd, argv, source, object[, compare, shell]},
with argv writing the single object. A shell command line replaces argv when
a recipe left variables for the shell to expand. The tool runs the commands, as a build system
would run them, and audits the objects they write. When the build wrote an
object of its own, compare names it, and the row says whether the two files
are the same bytes. It needs the RISC-V binutils of the
lane image and the driver named by argv.

An object passes when it has no offense: every instruction belongs to RV64GC
(no compressed instruction in an object of EvoCC, which emits .option norvc),
no data or zero fill stands in an executable section, and Tag_RISCV_arch
names RV64GC extensions only. The producer of an EvoCC object is the single
line "EvoCC VERSION TARGET" of .comment; a GCC line marks another producer.

The report is a JSON object with the objects, the totals and the commands
that did not produce an object. The exit status is 0 when no object has an
offense, no object has another producer than the one expected, and no command
failed.
"""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import lane  # noqa: E402  (the rules of the lane audit)

SCHEMA = "evocc-riscv64-audit-v1"
EXPECTED_PRODUCER = "evocc"
OFFENSES_KEPT = 20
READELF_COMMENT = ["riscv64-linux-gnu-readelf", "-p", ".comment"]


def producer(comment: str) -> tuple[str, list[str]]:
    """The producer named by a readelf -p .comment dump, and its lines."""
    lines = []
    for line in comment.splitlines():
        marker = line.find("]")
        if line.lstrip().startswith("[") and marker >= 0:
            lines.append(line[marker + 1:].strip())
    if any(line.startswith("GCC:") for line in lines):
        return "gcc", lines
    if any(line.startswith("EvoCC ") for line in lines):
        return "evocc", lines
    return "unknown", lines


def tool(argv: list[str]) -> str:
    done = subprocess.run(argv, capture_output=True, text=True, check=False)
    if done.returncode != 0:
        raise RuntimeError(f"{' '.join(argv)}: {done.stderr.strip()[:300]}")
    return done.stdout


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def audit_file(path: Path, compressed_allowed: bool) -> dict:
    """The audit row of one object file."""
    listing = tool([*lane.DISASSEMBLER, str(path)])
    attributes = tool([*lane.ATTRIBUTES, str(path)])
    unit = lane.Unit(path, "s", None, "gnu", (), True, not compressed_allowed)
    row = lane.audit_object(str(path), unit, listing, attributes)
    try:
        who, lines = producer(tool([*READELF_COMMENT, str(path)]))
    except RuntimeError:
        who, lines = "unknown", []
    row["producer"] = who
    row["comment"] = lines
    row["offense_count"] = len(row["offenses"])
    row["offenses"] = row["offenses"][:OFFENSES_KEPT]
    return row


def find_objects(paths: list[str]) -> list[Path]:
    found = []
    for name in paths:
        path = Path(name)
        found += sorted(path.rglob("*.o")) if path.is_dir() else [path]
    return found


def totals(rows: list[dict], failed: list[dict]) -> dict:
    producers: dict[str, int] = {}
    for row in rows:
        producers[row["producer"]] = producers.get(row["producer"], 0) + 1
    return {
        "objects": len(rows),
        "instructions": sum(row["instruction_count"] for row in rows),
        "compressed_instructions": sum(row["compressed_count"] for row in rows),
        "objects_with_offenses": sum(1 for row in rows if row["offense_count"]),
        "offenses": sum(row["offense_count"] for row in rows),
        "producers": dict(sorted(producers.items())),
        "arch": sorted({row["arch"] or "none" for row in rows}),
        "failed_commands": len(failed),
        "identical_to_build": sum(1 for row in rows if row.get("identical_to_build") is True),
        "different_from_build": sum(1 for row in rows if row.get("identical_to_build") is False),
    }


def clean(report: dict) -> bool:
    summary = report["totals"]
    return (summary["offenses"] == 0 and summary["failed_commands"] == 0
            and set(summary["producers"]) <= {EXPECTED_PRODUCER})


def run_units(commands: list[dict], limit: float) -> tuple[list[tuple[Path, dict]], list[dict]]:
    """Run the compile commands; the objects that exist after them, with their commands."""
    objects, failed = [], []
    for command in commands:
        start = time.monotonic()
        try:
            argv = ["sh", "-c", command["shell"]] if command.get("shell") else command["argv"]
            done = subprocess.run(argv, cwd=command["cwd"], capture_output=True,
                                  text=True, timeout=limit, check=False)
            status, stderr = done.returncode, done.stderr
        except subprocess.TimeoutExpired:
            status, stderr = None, "timeout"
        target = Path(command["object"])
        if status == 0 and target.is_file():
            objects.append((target, command))
        else:
            failed.append({"source": command["source"], "status": status,
                           "stderr": stderr.strip()[-400:],
                           "seconds": round(time.monotonic() - start, 1)})
    return objects, failed


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("mode", choices=("objects", "units"))
    parser.add_argument("paths", nargs="+", help="object paths, or the commands file of units")
    parser.add_argument("--out", type=Path)
    parser.add_argument("--limit", type=float, default=600.0, help="seconds for one compile command")
    parser.add_argument("--compressed", action="store_true",
                        help="admit compressed instructions (objects of another producer)")
    args = parser.parse_args(argv)
    failed: list[dict] = []
    if args.mode == "units":
        commands = json.loads(Path(args.paths[0]).read_text())
        objects, failed = run_units(commands, args.limit)
    else:
        objects = [(path, {}) for path in find_objects(args.paths)]
    rows = []
    for path, command in objects:
        row = audit_file(path, args.compressed)
        row["source"] = command.get("source")
        built = command.get("compare")
        row["identical_to_build"] = (sha256_file(path) == sha256_file(Path(built))
                                     if built and Path(built).is_file() else None)
        rows.append(row)
    report = {"schema": SCHEMA, "totals": totals(rows, failed), "objects": rows,
              "failed_commands": failed}
    text = json.dumps(report, indent=1)
    if args.out:
        args.out.write_text(text + "\n")
    else:
        print(text)
    summary = report["totals"]
    print(f"audit: {summary['objects']} objects, {summary['instructions']} instructions, "
          f"{summary['offenses']} offenses, producers {summary['producers']}, "
          f"{summary['failed_commands']} failed commands", file=sys.stderr)
    return 0 if clean(report) else 1


if __name__ == "__main__":
    sys.exit(main())
