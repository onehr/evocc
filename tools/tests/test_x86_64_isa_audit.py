"""The ISA audit must refuse what the baseline lacks and accept what the backend emits."""

from __future__ import annotations

import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest import mock

TOOL = Path(__file__).resolve().parents[1] / "x86_64_isa_audit.py"
_spec = importlib.util.spec_from_file_location("x86_64_isa_audit", TOOL)
audit = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(audit)

LISTING = """\
Disassembly of section .text:

0000000000000000 <main>:
   0:\tpush   %rbp
   1:\tmov    %rsp,%rbp
   4:\tlock cmpxchg %ecx,(%rdx)
   8:\trep stos %rax,%es:(%rdi)
   b:\tcs nopw 0x0(%rax,%rax,1)
  16:\tvaddsd %xmm1,%xmm0,%xmm0
  1a:\ttzcnt  %rax,%rax
  1f:\t(bad)
  20:\tret
"""


class Mnemonics(unittest.TestCase):
    def test_a_prefix_is_skipped_and_a_label_is_not_an_instruction(self) -> None:
        names = [name for _, name in audit.mnemonics(LISTING)]
        self.assertEqual(names, ["push", "mov", "cmpxchg", "stos", "nopw", "vaddsd", "tzcnt", "(bad)", "ret"])

    def test_the_address_of_each_instruction_is_kept(self) -> None:
        self.assertEqual(audit.mnemonics(LISTING)[2], ("4", "cmpxchg"))


class Allowlist(unittest.TestCase):
    def test_the_baseline_integer_and_sse2_instructions_are_allowed(self) -> None:
        for name in ("mov", "movslq", "movzbl", "movsbq", "cmovne", "setle", "jae", "imul", "idiv", "bswap",
                     "bsr", "cqto", "ud1l", "rdtsc", "mfence", "movss", "cvttsd2si", "cvtsi2sdq", "ucomisd",
                     "xorps", "andpd", "pxor", "cmpltsd", "ldmxcsr", "sqrtsd", "stos", "movsq"):
            with self.subTest(name=name):
                self.assertTrue(audit.allowed(name))

    def test_the_x87_forms_of_a_long_double_are_allowed(self) -> None:
        for name in ("fldt", "fstpt", "fstp", "fldz", "flds", "fldl", "fstps", "fstpl", "fildl", "fildll",
                     "fistpl", "fistpll", "fadds", "faddp", "fsubrp", "fmulp", "fdivrp", "fdivp", "fucomip",
                     "fcomip", "fnstcw", "fldcw", "pextrw", "pinsrw", "movw", "movl"):
            with self.subTest(name=name):
                self.assertTrue(audit.allowed(name))

    def test_the_instructions_of_a_user_template_are_read_like_the_rest(self) -> None:
        for name in ("rdtsc", "cpuid", "bswap", "xadd", "cmpxchg", "xchg", "sqrtsd", "movsb", "mul"):
            with self.subTest(name=name):
                self.assertTrue(audit.allowed(name))
        self.assertFalse(audit.allowed("rdrand"))

    def test_an_instruction_above_the_baseline_is_refused(self) -> None:
        for name in ("vaddsd", "vmovdqu", "vfmadd231sd", "tzcnt", "lzcnt", "popcnt", "andn", "bzhi", "shlx",
                     "pdep", "pshufb", "pmulld", "roundsd", "haddpd", "movbe", "cmpxchg16b", "fld", "fisttpl", "fisttpll",
                     "(bad)", ".byte", "rdrand", "crc32"):
            with self.subTest(name=name):
                self.assertFalse(audit.allowed(name))


class Rows(unittest.TestCase):
    def row(self, listing: str, machine: str = "Machine:  Advanced Micro Devices X86-64",
            comment: str = "  [     0]  EvoCC 0.1.0 x86_64-unknown-linux-gnu") -> dict:
        answers = {"objdump": listing, "readelf -h": machine, "readelf -p": comment}

        def tool(argv):
            return answers[" ".join(argv[:2]) if argv[0] == "readelf" else argv[0]]

        with mock.patch.object(audit.base, "tool", side_effect=tool):
            return audit.audit_file(Path("x.o"))

    def test_a_clean_object_of_evocc_has_no_offense(self) -> None:
        row = self.row("   0:\tpush   %rbp\n   1:\tret\n")
        self.assertEqual((row["instruction_count"], row["offense_count"], row["producer"]), (2, 0, "evocc"))
        self.assertEqual(row["mnemonics"], {"push": 1, "ret": 1})

    def test_each_instruction_above_the_baseline_is_an_offense_with_its_address(self) -> None:
        row = self.row(LISTING)
        self.assertEqual(row["offense_count"], 3)
        self.assertEqual(row["offenses"], ["16: vaddsd", "1a: tzcnt", "1f: (bad)"])

    def test_an_object_of_another_machine_is_an_offense(self) -> None:
        row = self.row("   0:\tret\n", machine="Machine: AArch64")
        self.assertEqual(row["offense_count"], 1)
        self.assertIn("machine", row["offenses"][0])

    def test_gcc_is_named_as_the_producer_of_its_own_object(self) -> None:
        row = self.row("   0:\tret\n", comment="  [     0]  GCC: (Debian 14.2.0-19) 14.2.0")
        self.assertEqual(row["producer"], "gcc")


class Totals(unittest.TestCase):
    def test_the_totals_count_objects_offenses_producers_and_distinct_mnemonics(self) -> None:
        rows = [{"instruction_count": 3, "offense_count": 0, "producer": "evocc", "mnemonics": {"mov": 2, "ret": 1}},
                {"instruction_count": 1, "offense_count": 1, "producer": "gcc", "mnemonics": {"mov": 1},
                 "identical_to_build": True}]
        totals = audit.totals(rows, [{"source": "z.c"}])
        self.assertEqual((totals["objects"], totals["instructions"], totals["distinct_mnemonics"]), (2, 4, 2))
        self.assertEqual((totals["offenses"], totals["objects_with_offenses"], totals["failed_commands"]), (1, 1, 1))
        self.assertEqual(totals["producers"], {"evocc": 1, "gcc": 1})
        self.assertEqual(totals["identical_to_build"], 1)


class Exit(unittest.TestCase):
    def run_main(self, rows: list[dict], failed: list[dict]) -> int:
        with tempfile.TemporaryDirectory() as tmp:
            commands = Path(tmp) / "commands.json"
            commands.write_text("[]")
            report = Path(tmp) / "report.json"
            with mock.patch.object(audit.base, "run_units", return_value=([(Path("a.o"), {})] * len(rows), failed)), \
                    mock.patch.object(audit, "audit_file", side_effect=rows):
                status = audit.main(["units", str(commands), "--out", str(report)])
            self.assertEqual(json.loads(report.read_text())["schema"], audit.SCHEMA)
            return status

    def test_the_status_is_zero_only_for_a_clean_corpus_of_evocc(self) -> None:
        clean = {"instruction_count": 1, "offense_count": 0, "producer": "evocc", "mnemonics": {"ret": 1}}
        self.assertEqual(self.run_main([clean], []), 0)
        self.assertEqual(self.run_main([dict(clean, offense_count=1, offenses=["0: vaddsd"])], []), 1)
        self.assertEqual(self.run_main([dict(clean, producer="gcc")], []), 1)
        self.assertEqual(self.run_main([clean], [{"source": "a.c"}]), 1)


if __name__ == "__main__":
    unittest.main()
