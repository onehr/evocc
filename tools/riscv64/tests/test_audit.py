"""The corpus audit must call an object clean only when the lane rules find no
offense in it and EvoCC is its only producer.

No test needs the RISC-V binutils or a container: the tool that decodes an
object is replaced by the text that the pinned image printed.
"""

from __future__ import annotations

import importlib.util
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

TOOLS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOLS))
_spec = importlib.util.spec_from_file_location("riscv64_audit", TOOLS / "audit.py")
audit = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(audit)

ARCH = ('Attribute Section: riscv\nFile Attributes\n  Tag_RISCV_stack_align: 16-bytes\n'
        '  Tag_RISCV_arch: "rv64i2p1_m2p0_a2p1_f2p2_d2p2_c2p0_zicsr2p0_zifencei2p0_zmmul1p0_zaamo1p0_zalrsc1p0"\n')
VECTOR_ARCH = ARCH.replace("zalrsc1p0", "zalrsc1p0_v1p0")
CLEAN = ("\nf.o:     file format elf64-littleriscv\n\n\nDisassembly of section .text:\n\n"
         "0000000000000000 <f>:\n   0:\t00150513          \taddi\ta0,a0,1\n   4:\t00008067          \tjalr\tzero,0(ra)\n")
COMPRESSED = CLEAN + "   8:\t0505                \tc.addi\ta0,1\n"
BITMANIP = CLEAN + "   8:\t60051513          \tclz\ta0,a0\n"
EVOCC = "String dump of section '.comment':\n  [     0]  EvoCC 0.1.0 riscv64-unknown-linux-gnu\n\n"
GCC = ("String dump of section '.comment':\n  [     0]  GCC: (Debian 14.2.0-19) 14.2.0\n"
       "  [    1f]  EvoCC 0.1.0 riscv64-unknown-linux-gnu\n\n")
OTHER = "String dump of section '.comment':\n  [     0]  tcc 0.9.27\n\n"


def answer(listing: str, attributes: str, comment: str):
    def tool(argv: list[str]) -> str:
        if "-d" in argv:
            return listing
        if argv[1:2] == ["-A"]:
            return attributes
        return comment
    return tool


class Producer(unittest.TestCase):
    def test_the_comment_of_an_evocc_object_names_evocc_alone(self) -> None:
        self.assertEqual(audit.producer(EVOCC), ("evocc", ["EvoCC 0.1.0 riscv64-unknown-linux-gnu"]))

    def test_a_gcc_line_marks_another_producer_even_beside_an_evocc_line(self) -> None:
        self.assertEqual(audit.producer(GCC)[0], "gcc")

    def test_an_unknown_comment_or_none_is_unknown(self) -> None:
        self.assertEqual(audit.producer(OTHER)[0], "unknown")
        self.assertEqual(audit.producer("")[0], "unknown")


class AuditFile(unittest.TestCase):
    def row(self, listing: str, attributes: str, comment: str, compressed: bool = False) -> dict:
        with mock.patch.object(audit, "tool", answer(listing, attributes, comment)):
            return audit.audit_file(Path("f.o"), compressed)

    def test_a_baseline_object_of_evocc_is_clean(self) -> None:
        row = self.row(CLEAN, ARCH, EVOCC)
        self.assertEqual((row["offense_count"], row["producer"], row["instruction_count"]), (0, "evocc", 2))

    def test_a_compressed_instruction_is_an_offense_in_an_object_of_evocc_only(self) -> None:
        self.assertEqual(self.row(COMPRESSED, ARCH, EVOCC)["offenses"][0]["kind"], "compressed")
        self.assertEqual(self.row(COMPRESSED, ARCH, GCC, compressed=True)["offense_count"], 0)

    def test_an_instruction_of_another_extension_and_an_extension_attribute_are_offenses(self) -> None:
        self.assertEqual(self.row(BITMANIP, ARCH, EVOCC)["offenses"][0]["kind"], "extension")
        attribute = self.row(CLEAN, VECTOR_ARCH, EVOCC)["offenses"]
        self.assertEqual([offense["kind"] for offense in attribute], ["attribute"])

    def test_the_kept_offenses_are_limited_and_all_are_counted(self) -> None:
        listing = CLEAN + "".join(f"   {8 + 4 * n:x}:\t60051513          \tclz\ta0,a0\n" for n in range(40))
        row = self.row(listing, ARCH, EVOCC)
        self.assertEqual((len(row["offenses"]), row["offense_count"]), (audit.OFFENSES_KEPT, 40))


class Totals(unittest.TestCase):
    def rows(self, *producers: str) -> list[dict]:
        return [{"producer": who, "instruction_count": 10, "compressed_count": 0, "offense_count": 0,
                 "arch": "rv64gc", "identical_to_build": flag}
                for who, flag in zip(producers, [True, False, None] * 3)]

    def test_the_totals_count_the_objects_instructions_producers_and_equal_builds(self) -> None:
        totals = audit.totals(self.rows("evocc", "evocc", "evocc"), [])
        self.assertEqual((totals["objects"], totals["instructions"], totals["producers"]),
                         (3, 30, {"evocc": 3}))
        self.assertEqual((totals["identical_to_build"], totals["different_from_build"]), (1, 1))

    def test_a_report_is_clean_only_for_evocc_without_offenses_or_failed_commands(self) -> None:
        def report(rows: list[dict], failed: list[dict]) -> dict:
            return {"totals": audit.totals(rows, failed)}
        self.assertTrue(audit.clean(report(self.rows("evocc"), [])))
        self.assertFalse(audit.clean(report(self.rows("evocc", "gcc"), [])))
        self.assertFalse(audit.clean(report(self.rows("evocc"), [{"source": "a.c"}])))
        offended = self.rows("evocc")
        offended[0]["offense_count"] = 1
        self.assertFalse(audit.clean(report(offended, [])))


class RunUnits(unittest.TestCase):
    def test_a_command_that_writes_its_object_is_kept_and_one_that_does_not_is_reported(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            good, bad = Path(tmp) / "good.o", Path(tmp) / "bad.o"
            commands = [
                {"cwd": tmp, "source": "a.c", "object": str(good), "argv": ["sh", "-c", f"echo x > {good}"]},
                {"cwd": tmp, "source": "b.c", "object": str(bad), "argv": ["sh", "-c", "echo broken >&2; exit 3"]},
                {"cwd": tmp, "source": "c.c", "object": str(bad), "argv": ["sh", "-c", "exit 0"]},
            ]
            objects, failed = audit.run_units(commands, 30)
        self.assertEqual([path.name for path, _ in objects], ["good.o"])
        self.assertEqual([(entry["source"], entry["status"]) for entry in failed], [("b.c", 3), ("c.c", 0)])
        self.assertIn("broken", failed[0]["stderr"])

    def test_a_shell_command_line_expands_the_variables_that_a_recipe_left(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            made = Path(tmp) / "made.o"
            commands = [{"cwd": tmp, "source": "a.c", "object": str(made),
                         "argv": ["ignored"], "shell": f"WHERE={tmp}; echo made > $WHERE/made.o"}]
            objects, failed = audit.run_units(commands, 30)
        self.assertEqual(([path.name for path, _ in objects], failed), (["made.o"], []))

    def test_a_command_that_outlasts_its_limit_is_reported(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            commands = [{"cwd": tmp, "source": "a.c", "object": f"{tmp}/a.o", "argv": ["sleep", "5"]}]
            _, failed = audit.run_units(commands, 0.2)
        self.assertEqual((failed[0]["status"], failed[0]["stderr"]), (None, "timeout"))


class Main(unittest.TestCase):
    def test_the_report_of_a_directory_of_objects_is_written_and_decides_the_status(self) -> None:
        for comment, status in ((EVOCC, 0), (GCC, 1)):
            with self.subTest(status=status), tempfile.TemporaryDirectory() as tmp:
                (Path(tmp) / "f.o").write_bytes(b"\x7fELF")
                out = Path(tmp) / "report.json"
                with mock.patch.object(audit, "tool", answer(CLEAN, ARCH, comment)):
                    code = audit.main(["objects", tmp, "--out", str(out)])
                report = json.loads(out.read_text())
                self.assertEqual((code, report["schema"], report["totals"]["objects"]), (status, audit.SCHEMA, 1))


if __name__ == "__main__":
    unittest.main()
