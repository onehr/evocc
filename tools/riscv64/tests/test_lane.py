"""The lane must refuse unclear manifests, build the intended commands and
report no pass that the guest results do not show.

No test starts a container or runs a RISC-V program. The container calls
are replaced, and the guest executor runs only host shell commands.
"""

from __future__ import annotations

import collections
import contextlib
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import subprocess
import tempfile
import time
import unittest
from unittest import mock

_spec = importlib.util.spec_from_file_location(
    "riscv64_lane", Path(__file__).resolve().parents[1] / "lane.py"
)
lane = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(lane)

# objdump -d -M no-aliases output from the pinned image, byte for byte.
# GNU as assembled tests/riscv64/lane/offenses.s.
NORVC_LISTING = """
obj/offenses.o:     file format elf64-littleriscv


Disassembly of section .text:

0000000000000000 <offenses>:
   0:\t00150513          \taddi\ta0,a0,1
   4:\t0505                \t.insn\t2, 0x0505
   6:\t60051513          \tclz\ta0,a0
   a:\t0d0572d7          \tvsetvli\tt0,a0,e32,m1,ta,ma
   e:\t00008067          \tjalr\tzero,0(ra)
"""

# GNU as assembled RV64GC instructions with data, a Zbb instruction and a
# zero-filled section.
MIXED_LISTING = """
mix.o:     file format elf64-littleriscv


Disassembly of section .text:

0000000000000000 <f>:
   0:\t1141                \tc.addi\tsp,-16
   2:\te406                \tc.sdsp\tra,8(sp)
   4:\t4505                \tc.li\ta0,1
   6:\t85aa                \tc.mv\ta1,a0
   8:\t00000097          \tauipc\tra,0x0
   c:\t000080e7          \tjalr\tra,0(ra) # 8 <f+0x8>
  10:\t60a2                \tc.ldsp\tra,8(sp)
  12:\t0141                \tc.addi\tsp,16
  14:\t8082                \tc.jr\tra
  16:\t0001                \tc.addi\tzero,0
  18:\t00000013          \taddi\tzero,zero,0
  1c:\t12345678          \t.word\t0x12345678
  20:\t60051513          \tclz\ta0,a0
  24:\t40c58533          \tsub\ta0,a1,a2
  28:\t60051513          \t.word\t0x60051513
  2c:\t8330000f          \tfence.tso
  30:\t1405a52f          \tlr.w.aq\ta0,(a1)
  34:\t06b6352f          \tamoadd.d.aqrl\ta0,a1,(a2)
  38:\te0050553          \tfmv.x.w\ta0,fa0
  3c:\t42058553          \tfcvt.d.s\tfa0,fa1
  40:\t00302573          \tcsrrs\ta0,fcsr,zero
  44:\t0000100f          \tfence.i
  48:\t00150513          \taddi\ta0,a0,1
  4c:\t00000013          \taddi\tzero,zero,0

Disassembly of section .text.other:

0000000000000000 <h>:
\t...
   8:\t00008067          \tjalr\tzero,0(ra)
"""

# The LLVM assembler writes no mapping symbol for .option arch, so objdump
# cannot decode the Zbb word.
LLVM_UNDECODED = "  20:\t60051513          \t.insn\t4, 0x60051513"

GNU_ARCH = 'Tag_RISCV_arch: "rv64i2p0_m2p0_a2p0_f2p0_d2p0_c2p0_zmmul1p0_zaamo1p0_zalrsc1p0"'
LLVM_ARCH = 'Tag_RISCV_arch: "rv64i2p1_m2p0_a2p1_f2p2_d2p2_c2p0_zicsr2p0_zifencei2p0_zmmul1p0"'
GCC_ARCH = ('Tag_RISCV_arch: "rv64i2p1_m2p0_a2p1_f2p2_d2p2_c2p0_zicsr2p0_zifencei2p0'
            '_zmmul1p0_zaamo1p0_zalrsc1p0"')


def attributes(arch_line: str) -> str:
    return f"Attribute Section: riscv\nFile Attributes\n  {arch_line}\n"


class Repository:
    """A temporary repository root that holds a manifest and its inputs."""

    def __init__(self, test: unittest.TestCase):
        directory = tempfile.TemporaryDirectory()
        test.addCleanup(directory.cleanup)
        self.root = Path(directory.name).resolve()
        self.tests = self.root / "tests"
        self.tests.mkdir()

    def write(self, name: str, text: str = "") -> Path:
        path = self.tests / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        return path

    def manifest(self, cases, **fields) -> Path:
        return self.write("lane.json", json.dumps({"schema": lane.SCHEMA, "cases": cases, **fields}))

    def load(self, cases, **fields):
        return lane.load_manifest(self.manifest(cases, **fields), self.root)

    def case(self, **fields):
        for name in ("main.c", "callee.c", "callee.s", "driver.c", "unit.s", "other.s", "shape.h"):
            if not (self.tests / name).exists():
                self.write(name, "int x;\n")
        fields.setdefault("name", "probe")
        fields.setdefault("units", ["main.c"])
        return self.load([fields])[0]


def row(step_id, exit=0, signal=None, timed_out=False, missing_tool=False) -> dict:
    status = None if missing_tool else (128 + signal if signal is not None else exit)
    return {"id": step_id, "exit": None if signal is not None or missing_tool else exit,
            "signal": signal, "status": status, "timed_out": timed_out,
            "missing_tool": missing_tool, "seconds": 0.0}


def step(case, step_id):
    return next(item for item in case.steps if item.id == step_id)


class ManifestTest(unittest.TestCase):
    def setUp(self):
        self.repo = Repository(self)

    def refused(self, cases=None, text=None, **fields):
        path = self.repo.write("lane.json", text) if text is not None else self.repo.manifest(cases, **fields)
        with self.assertRaises(lane.ManifestError) as caught:
            lane.load_manifest(path, self.repo.root)
        return str(caught.exception)

    def test_a_case_without_options_compiles_with_gcc_links_and_expects_exit_0(self):
        case = self.repo.case(units=["callee.c", "driver.c"])
        self.assertEqual([unit.compiler for unit in case.units], ["gcc", "gcc"])
        self.assertEqual([unit.assembler for unit in case.units], [None, None])
        self.assertTrue(case.link)
        self.assertEqual(case.timeout, lane.RUN_TIMEOUT)
        self.assertEqual(case.expect, lane.Expect(None, 0, None, None, None, ()))

    def test_unit_fields_override_the_case_defaults(self):
        case = self.repo.case(compiler="clang", assembler="llvm", units=[
            "callee.c", {"path": "driver.c", "compiler": "gcc", "flags": ["-O0"]},
            "unit.s", {"path": "other.s", "assembler": "gnu", "audit": False}])
        self.assertEqual([(unit.compiler, unit.assembler) for unit in case.units],
                         [("clang", None), ("gcc", None), (None, "llvm"), (None, "gnu")])
        self.assertEqual(case.units[1].flags, ("-O0",))
        self.assertFalse(case.units[3].audit)

    def test_an_unknown_field_is_refused_at_every_level(self):
        self.repo.case()
        unit = {"name": "probe", "units": ["main.c"]}
        self.assertIn("'expected'", self.refused([{**unit, "expected": {}}]))
        self.assertIn("'note'", self.refused([unit], note="x"))
        self.assertIn("'opt'", self.refused([{"name": "probe", "units": [{"path": "main.c", "opt": "-O1"}]}]))
        self.assertIn("'status'", self.refused([{**unit, "expect": {"status": 133}}]))

    def test_a_repeated_field_is_refused_instead_of_keeping_the_last_one(self):
        self.repo.case()
        text = ('{"schema": "evocc-riscv64-lane-v1", "cases": [{"name": "probe", '
                '"units": ["main.c"], "expect": {"exit": 0, "exit": 1}}]}')
        self.assertIn("duplicate", self.refused(text=text))

    def test_another_schema_and_invalid_json_are_refused(self):
        self.assertIn("schema", self.refused(text='{"schema": "v0", "cases": []}'))
        self.assertIn("not JSON", self.refused(text="{"))

    def test_every_input_must_resolve_inside_the_repository(self):
        outside = tempfile.TemporaryDirectory()
        self.addCleanup(outside.cleanup)
        foreign = Path(outside.name) / "foreign.c"
        foreign.write_text("int x;\n")
        self.repo.case()
        self.assertIn("outside", self.refused([{"name": "probe", "units": [str(foreign)]}]))
        self.assertIn("outside", self.refused([{"name": "probe", "units": ["main.c"],
                                                "headers": [str(foreign)]}]))
        manifest = Path(outside.name) / "lane.json"
        manifest.write_text(json.dumps({"schema": lane.SCHEMA, "cases": []}))
        with self.assertRaisesRegex(lane.ManifestError, "outside"):
            lane.load_manifest(manifest, self.repo.root)

    def test_missing_files_and_other_suffixes_are_refused(self):
        self.repo.write("shape.h", "")
        self.assertIn("not a file", self.refused([{"name": "probe", "units": ["absent.c"]}]))
        self.assertIn("neither", self.refused([{"name": "probe", "units": ["shape.h"]}]))

    def test_names_must_be_unique(self):
        self.repo.case()
        unit = {"name": "probe", "units": ["main.c"]}
        self.assertIn("two cases", self.refused([unit, unit]))
        self.assertIn("object name", self.refused([{"name": "probe", "units": ["callee.c", "callee.s"]}]))
        self.assertIn("one name", self.refused([{"name": "probe", "units": ["main.c"],
                                                 "headers": ["main.c"]}]))
        self.assertIn("name", self.refused([{"name": "../escape", "units": ["main.c"]}]))

    def test_assembly_takes_no_compiler_and_tools_must_be_known(self):
        self.repo.case()
        self.assertIn("no compiler", self.refused([{"name": "probe",
                                                    "units": [{"path": "unit.s", "compiler": "gcc"}]}]))
        self.assertIn("compiler", self.refused([{"name": "probe", "units": ["main.c"], "compiler": "tcc"}]))
        self.assertIn("assembler", self.refused([{"name": "probe",
                                                  "units": [{"path": "unit.s", "assembler": ["gnu"]}]}]))

    def test_exit_and_signal_exclude_each_other_and_signals_use_linux_names(self):
        self.repo.case()
        unit = {"name": "probe", "units": ["main.c"]}
        self.assertIn("both exit and signal", self.refused([{**unit, "expect": {"exit": 133, "signal": "SIGTRAP"}}]))
        self.assertIn("signal", self.refused([{**unit, "expect": {"signal": "SIGINFO"}}]))
        self.assertIn("exit status", self.refused([{**unit, "expect": {"exit": 256}}]))
        self.assertIn("exit status", self.refused([{**unit, "expect": {"exit": True}}]))
        case = self.repo.case(expect={"signal": "SIGTRAP"})
        self.assertEqual((case.expect.exit, case.expect.signal), (None, "SIGTRAP"))

    def test_a_failing_step_must_be_a_planned_build_step_with_a_failure_status(self):
        self.repo.case()
        unit = {"name": "probe", "units": ["unit.s"]}
        self.assertIn("failing_step", self.refused([{**unit, "expect": {"failing_step": "run"}}]))
        self.assertIn("failing_step", self.refused([{**unit, "expect": {"failing_step": "assemble:other.s"}}]))
        self.assertIn("is 0", self.refused([{**unit, "expect": {"failing_step": "assemble:unit.s", "exit": 0}}]))
        self.assertIn("signal or stdout", self.refused(
            [{**unit, "expect": {"failing_step": "link", "stdout": ""}}]))
        case = self.repo.case(units=["unit.s"], expect={"failing_step": "assemble:unit.s"})
        self.assertEqual((case.expect.failing_step, case.expect.exit), ("assemble:unit.s", None))

    def test_the_mode_is_static_pie_or_shared_and_a_shared_unit_needs_the_shared_mode(self):
        for mode in ("static", "pie"):
            case = self.repo.case(name=f"plain-{mode}", mode=mode)
            self.assertEqual(step(case, "link").argv[1], "-static" if mode == "static" else "-pie")
        with self.assertRaises(lane.ManifestError):
            self.repo.case(mode="dynamic")
        with self.assertRaises(lane.ManifestError):
            self.repo.case(units=[{"path": "callee.c", "shared": True}, "driver.c"])
        with self.assertRaises(lane.ManifestError):
            self.repo.case(mode="shared", units=["callee.c", "driver.c"])
        with self.assertRaises(lane.ManifestError):
            self.repo.case(mode="shared", units=[{"path": "callee.c", "shared": True}])
        with self.assertRaises(lane.ManifestError):
            self.repo.case(mode="shared", link=False,
                           units=[{"path": "callee.c", "shared": True}, "driver.c"])

    def test_a_case_without_a_link_has_no_run_to_expect(self):
        self.repo.case()
        unit = {"name": "probe", "units": ["unit.s"], "link": False}
        self.assertIn("no run", self.refused([{**unit, "expect": {"exit": 0}}]))
        self.assertIn("no link", self.refused([{**unit, "args": ["x"]}]))
        case = self.repo.case(units=["unit.s"], link=False, expect={"offenses": ["clz"]})
        self.assertEqual((case.expect.exit, case.expect.offenses), (None, ("clz",)))
        self.assertEqual([item.kind for item in case.steps], ["assemble", "disassemble", "attributes"])

    def test_expected_stdout_comes_from_text_or_a_file_but_not_both(self):
        self.repo.write("probe.expected", "probe ok\n")
        case = self.repo.case(expect={"stdout_file": "probe.expected"})
        self.assertEqual(case.expect.stdout, b"probe ok\n")
        self.assertEqual(self.repo.case(expect={"stdout": "x\n"}).expect.stdout, b"x\n")
        self.assertIn("both stdout", self.refused(
            [{"name": "probe", "units": ["main.c"], "expect": {"stdout": "", "stdout_file": "probe.expected"}}]))

    def test_the_run_timeout_must_be_positive_and_bounded(self):
        self.repo.case()
        for timeout in (0, -1, True, lane.MAX_TIMEOUT + 1, "10"):
            with self.subTest(timeout=timeout):
                self.assertIn("timeout", self.refused([{"name": "probe", "units": ["main.c"],
                                                        "timeout": timeout}]))

    def test_norvc_reads_directives_but_not_comments(self):
        self.assertTrue(lane.requests_norvc("\t.option\tnorvc\n\t.text\n"))
        self.assertTrue(lane.requests_norvc(".text ; .option norvc\n"))
        self.assertFalse(lane.requests_norvc("# .option norvc\n\tnop\n"))
        self.assertFalse(lane.requests_norvc(".option norvc\n.option rvc\n"))
        self.assertFalse(lane.requests_norvc(".option push\n.option arch, +zbb\n"))
        self.repo.write("unit.s", "\t.option norvc\n\tnop\n")
        self.assertTrue(self.repo.case(units=["unit.s"]).units[0].norvc)


class CommandTest(unittest.TestCase):
    def setUp(self):
        self.repo = Repository(self)

    def test_gcc_and_clang_compile_a_c_unit_with_o2_before_the_unit_flags(self):
        case = self.repo.case(units=["callee.c", {"path": "driver.c", "compiler": "clang",
                                                  "flags": ["-O0", "-DX"]}])
        self.assertEqual(step(case, "compile:callee.c").argv, (
            "riscv64-linux-gnu-gcc-14", "-march=rv64gc", "-mabi=lp64d", "-O2",
            "-c", "src/callee.c", "-o", "obj/callee.o"))
        self.assertEqual(step(case, "compile:driver.c").argv, (
            "clang-19", "--target=riscv64-linux-gnu", "-march=rv64gc", "-mabi=lp64d", "-O2",
            "-O0", "-DX", "-c", "src/driver.c", "-o", "obj/driver.o"))

    def test_gnu_and_llvm_assemble_a_s_unit(self):
        case = self.repo.case(units=[{"path": "unit.s", "flags": ["--fatal-warnings"]},
                                     {"path": "callee.s", "assembler": "llvm"}])
        self.assertEqual(step(case, "assemble:unit.s").argv, (
            "riscv64-linux-gnu-as", "-march=rv64gc", "-mabi=lp64d", "--fatal-warnings",
            "src/unit.s", "-o", "obj/unit.o"))
        self.assertEqual(step(case, "assemble:callee.s").argv, (
            "clang-19", "--target=riscv64-linux-gnu", "-march=rv64gc", "-mabi=lp64d", "-c",
            "src/callee.s", "-o", "obj/callee.o"))

    def test_a_c_unit_with_an_assembler_goes_through_compiler_assembly(self):
        case = self.repo.case(units=[{"path": "callee.c", "assembler": "llvm"}, "driver.c"])
        self.assertEqual([item.id for item in case.steps][:3],
                         ["compile:callee.c", "assemble:callee.s", "compile:driver.c"])
        self.assertEqual(step(case, "compile:callee.c").argv, (
            "riscv64-linux-gnu-gcc-14", "-march=rv64gc", "-mabi=lp64d", "-O2",
            "-S", "src/callee.c", "-o", "asm/callee.s"))
        self.assertEqual(step(case, "assemble:callee.s").argv[-3:], ("asm/callee.s", "-o", "obj/callee.o"))
        self.assertEqual(step(case, "assemble:callee.s").argv[0], "clang-19")

    def test_audits_follow_the_objects_and_precede_the_link(self):
        case = self.repo.case(units=["callee.c", {"path": "driver.c", "audit": False}])
        self.assertEqual([item.id for item in case.steps], [
            "compile:callee.c", "compile:driver.c", "disassemble:callee.o", "attributes:callee.o",
            "link", "run"])
        disassemble = step(case, "disassemble:callee.o")
        self.assertEqual(disassemble.argv, (
            "riscv64-linux-gnu-objdump", "-d", "-M", "no-aliases", "obj/callee.o"))
        self.assertEqual(disassemble.stdout, "obj/callee.o.dis")
        self.assertEqual(step(case, "attributes:callee.o").argv, (
            "riscv64-linux-gnu-readelf", "-A", "obj/callee.o"))

    def test_the_link_is_static_and_qemu_runs_the_executable_with_the_case_timeout(self):
        case = self.repo.case(name="pair", units=["callee.c", "driver.c"], link_flags=["-lm"],
                              args=["one", "two"], timeout=3)
        self.assertEqual(step(case, "link").argv, (
            "riscv64-linux-gnu-gcc-14", "-static", "obj/callee.o", "obj/driver.o", "-lm",
            "-o", "pair.exe"))
        self.assertEqual(step(case, "run").argv, ("qemu-riscv64", "pair.exe", "one", "two"))
        self.assertEqual(step(case, "run").timeout, 3)
        self.assertEqual({item.timeout for item in case.steps if item.kind != "run"}, {lane.BUILD_TIMEOUT})

    def test_a_pie_case_compiles_with_fpie_links_pie_and_runs_with_the_cross_sysroot(self):
        case = self.repo.case(name="pair", units=["callee.c", "driver.c"], mode="pie", link_flags=["-lm"],
                              args=["one"])
        self.assertEqual(step(case, "compile:callee.c").argv, (
            "riscv64-linux-gnu-gcc-14", "-march=rv64gc", "-mabi=lp64d", "-O2", "-fPIE", "-c",
            "src/callee.c", "-o", "obj/callee.o"))
        self.assertEqual(step(case, "link").argv, (
            "riscv64-linux-gnu-gcc-14", "-pie", "obj/callee.o", "obj/driver.o", "-lm", "-o", "pair.exe"))
        self.assertEqual(step(case, "run").argv, (
            "qemu-riscv64", "-L", "/usr/riscv64-linux-gnu", "pair.exe", "one"))

    def test_a_shared_case_links_its_shared_units_into_libcase_and_the_rest_against_it(self):
        case = self.repo.case(name="pair", mode="shared",
                              units=[{"path": "unit.s", "shared": True}, {"path": "callee.c", "shared": True},
                                     "driver.c"])
        self.assertEqual(step(case, "compile:callee.c").argv[3:5], ("-O2", "-fPIC"))
        self.assertEqual(step(case, "compile:driver.c").argv[3:5], ("-O2", "-fPIE"))
        self.assertEqual(step(case, "link:libcase.so").argv, (
            "riscv64-linux-gnu-gcc-14", "-shared", "obj/unit.o", "obj/callee.o", "-o", "libcase.so"))
        self.assertEqual(step(case, "link").argv, (
            "riscv64-linux-gnu-gcc-14", "-pie", "obj/driver.o", "-L.", "-lcase", "-Wl,-rpath,$ORIGIN",
            "-o", "pair.exe"))
        self.assertEqual(step(case, "run").argv[:3], ("qemu-riscv64", "-L", "/usr/riscv64-linux-gnu"))

    def test_the_container_mounts_only_the_work_directory_without_network(self):
        work = self.repo.root / "target" / "riscv64-lane" / "lane"
        argv = lane.container_argv(work, "evocc-riscv64-lane-test")
        self.assertEqual(argv[:3], [lane.CONTAINER, "run", "--rm"])
        self.assertEqual([argv[index + 1] for index, item in enumerate(argv) if item == "-v"],
                         [f"{work}:/work"])
        for option, value in (("--network", "none"), ("--cpus", "2"), ("--memory", "2G"),
                              ("--platform", "linux/arm64")):
            self.assertEqual(argv[argv.index(option) + 1], value)
        self.assertEqual(argv[argv.index(lane.IMAGE):],
                         [lane.IMAGE, "python3", "-I", "-B", "/work/lane.py", "guest", "/work/plan.json"])

    def test_the_work_directory_defaults_under_target_and_stays_in_the_repository(self):
        manifest = self.repo.tests / "abi.json"
        self.assertEqual(lane.work_directory(manifest, None, self.repo.root),
                         self.repo.root / "target" / "riscv64-lane" / "abi")
        with self.assertRaises(lane.ManifestError):
            lane.work_directory(manifest, self.repo.root, self.repo.root)
        with self.assertRaises(lane.ManifestError):
            lane.work_directory(manifest, self.repo.root.parent / "elsewhere", self.repo.root)

    def test_the_plan_lists_every_step_for_the_guest(self):
        case = self.repo.case(units=["unit.s"])
        plan = lane.plan_document([case])
        self.assertEqual(plan["schema"], lane.PLAN_SCHEMA)
        self.assertEqual(plan["cases"][0]["directory"], "cases/probe")
        self.assertEqual([item["id"] for item in plan["cases"][0]["steps"]], [item.id for item in case.steps])
        self.assertEqual(plan["cases"][0]["steps"][-1],
                         {"id": "run", "argv": ["qemu-riscv64", "probe.exe"], "timeout": 10,
                          "stdout": "log/05.out", "stderr": "log/05.err"})

    def test_prepare_copies_inputs_and_deletes_only_its_own_directory(self):
        case = self.repo.case(units=["main.c"], headers=["shape.h"])
        manifest = self.repo.tests / "lane.json"
        work = self.repo.root / "target" / "lane"
        work.mkdir(parents=True)
        (work / "keep.txt").write_text("not a lane directory\n")
        with self.assertRaisesRegex(lane.ManifestError, "not empty"):
            lane.prepare(work, [case], b"{}", manifest)
        self.assertTrue((work / "keep.txt").exists())
        (work / "keep.txt").unlink()
        lane.prepare(work, [case], b"{}", manifest)
        (work / "stale.txt").write_text("from an earlier run\n")
        lane.prepare(work, [case], b"{}", manifest)
        self.assertFalse((work / "stale.txt").exists())
        self.assertEqual(sorted(path.name for path in (work / "cases" / "probe" / "src").iterdir()),
                         ["main.c", "shape.h"])
        self.assertEqual((work / "plan.json").read_bytes(), b"{}")
        self.assertTrue((work / "lane.py").is_file())

    def test_prepare_refuses_a_work_directory_that_holds_an_input(self):
        case = self.repo.case()
        with self.assertRaisesRegex(lane.ManifestError, "inside the work directory"):
            lane.prepare(self.repo.tests, [case], b"{}", self.repo.tests / "lane.json")


class ComparisonTest(unittest.TestCase):
    def setUp(self):
        self.repo = Repository(self)
        self.work = self.repo.root / "work"

    def evaluate(self, case, rows, logs=None, failure=None):
        """Write the step logs the guest would leave and compare the rows."""
        directory = self.work / "cases" / case.name
        for name in ("log", "obj", "asm"):
            (directory / name).mkdir(parents=True, exist_ok=True)
        for step_id, (stdout, stderr) in (logs or {}).items():
            item = step(case, step_id)
            (directory / item.stdout).write_bytes(stdout)
            (directory / item.stderr).write_bytes(stderr)
        return lane.evaluate(case, rows, self.work, failure, lane.IMAGE_DIGEST)

    def all_rows(self, case, **last):
        return [row(item.id) for item in case.steps[:-1]] + [row(case.steps[-1].id, **last)]

    def audit_logs(self, case, listing="", arch=GCC_ARCH):
        return {item.id: ((listing if item.kind == "disassemble" else attributes(arch)).encode(), b"")
                for item in case.steps if item.kind in ("disassemble", "attributes")}

    def test_a_run_with_the_expected_status_and_stdout_passes(self):
        case = self.repo.case(expect={"stdout": "probe ok\n"})
        record = self.evaluate(case, self.all_rows(case),
                               {"run": (b"probe ok\n", b""), **self.audit_logs(case)})
        self.assertTrue(record["pass"], record["failures"])
        self.assertEqual(record["steps"][-1]["stdout"], "probe ok\n")
        self.assertEqual(record["image"], f"{lane.IMAGE}@{lane.IMAGE_DIGEST}")

    def test_a_different_stdout_fails_and_names_the_line(self):
        case = self.repo.case(expect={"stdout": "a ok\nb ok\n"})
        record = self.evaluate(case, self.all_rows(case),
                               {"run": (b"a ok\nb FAIL 0x4\n", b""), **self.audit_logs(case)})
        self.assertFalse(record["pass"])
        self.assertEqual(record["failures"],
                         ["run stdout differs at line 2: b'b FAIL 0x4', expected b'b ok'"])

    def test_a_trap_and_a_normal_exit_with_status_133_are_different_outcomes(self):
        trap = self.repo.case(name="trap", expect={"signal": "SIGTRAP"})
        normal = self.repo.case(name="normal", expect={"exit": 133})
        killed, exited = {"signal": 5}, {"exit": 133}
        outcomes = {}
        for case in (trap, normal):
            for label, last in (("killed", killed), ("exited", exited)):
                record = self.evaluate(case, self.all_rows(case, **last), self.audit_logs(case))
                outcomes[case.name, label] = (record["pass"], record["failures"],
                                              record["steps"][-1]["signal"], record["steps"][-1]["status"])
        self.assertEqual(outcomes["trap", "killed"], (True, [], "SIGTRAP", 133))
        self.assertEqual(outcomes["trap", "exited"], (False, ["run exited 133, expected SIGTRAP"], None, 133))
        self.assertEqual(outcomes["normal", "exited"], (True, [], None, 133))
        self.assertEqual(outcomes["normal", "killed"],
                         (False, ["run was killed by SIGTRAP, expected exit 133"], "SIGTRAP", 133))

    def test_a_timeout_or_a_missing_tool_is_never_a_pass(self):
        case = self.repo.case()
        record = self.evaluate(case, self.all_rows(case, signal=9, timed_out=True), self.audit_logs(case))
        self.assertEqual(record["failures"], ["run: timed out after 10 s"])
        broken = self.repo.case(name="broken", units=["unit.s"],
                                expect={"failing_step": "assemble:unit.s"})
        record = self.evaluate(broken, [row("assemble:unit.s", missing_tool=True)])
        self.assertEqual(record["failures"],
                         ["assemble:unit.s: riscv64-linux-gnu-as is missing or cannot start in the image"])

    def test_an_expected_failure_must_exit_nonzero_with_the_named_status_and_text(self):
        case = self.repo.case(units=["unit.s"], expect={
            "failing_step": "assemble:unit.s", "exit": 1, "stderr_contains": "Error: junk"})
        logs = {"assemble:unit.s": (b"", b"unit.s:1: Error: junk at end of line\n")}
        cases = {
            "refused": ([row("assemble:unit.s", exit=1)], logs, []),
            "wrong text": ([row("assemble:unit.s", exit=1)],
                           {"assemble:unit.s": (b"", b"unit.s:1: Error: bad expression\n")},
                           ["assemble:unit.s: stderr lacks 'Error: junk'"]),
            "other status": ([row("assemble:unit.s", exit=2)], logs,
                             ["assemble:unit.s: exited 2, expected exit 1"]),
            "accepted": ([row("assemble:unit.s", exit=0)], logs,
                         ["assemble:unit.s: exited 0, expected a failure exit"]),
            "killed": ([row("assemble:unit.s", signal=11)], logs,
                       ["assemble:unit.s: was killed by SIGSEGV, expected a failure exit"]),
            "not run": ([], None, ["assemble:unit.s did not run"]),
        }
        for label, (rows, step_logs, failures) in cases.items():
            with self.subTest(label):
                self.assertEqual(self.evaluate(case, rows, step_logs)["failures"], failures)

    def test_an_unexpected_build_failure_stops_the_case_with_one_reason(self):
        case = self.repo.case(units=["callee.c", "driver.c"])
        record = self.evaluate(case, [row("compile:callee.c"), row("compile:driver.c", exit=1)])
        self.assertEqual(record["failures"], ["compile:driver.c: exited 1"])
        self.assertEqual([item["step"] for item in record["steps"]], ["compile:callee.c", "compile:driver.c"])

    def test_a_case_without_rows_did_not_run(self):
        case = self.repo.case()
        self.assertEqual(self.evaluate(case, [])["failures"], ["run did not run"])

    def test_a_container_failure_fails_a_case_whose_rows_look_complete(self):
        case = self.repo.case()
        record = self.evaluate(case, self.all_rows(case), self.audit_logs(case),
                               failure="container run exited 1: boom")
        self.assertFalse(record["pass"])
        self.assertEqual(record["failures"], ["container run exited 1: boom"])

    def test_audit_offenses_must_equal_the_expected_list(self):
        listing = "0000000000000000 <f>:\n   0:\t60051513          \tclz\ta0,a0\n"
        for expected, failures in (([], ["audit offenses ['clz'] differ from the expected []"]),
                                   (["clz"], []), (["clz", "clz"], [
                                       "audit offenses ['clz'] differ from the expected ['clz', 'clz']"])):
            with self.subTest(expected=expected):
                case = self.repo.case(units=["unit.s"], link=False, expect={"offenses": expected})
                record = self.evaluate(case, self.all_rows(case), self.audit_logs(case, listing))
                self.assertEqual(record["failures"], failures)
                self.assertEqual(record["audits"][0]["offenses"][0]["address"], "0x0")

    def test_outputs_and_sources_carry_their_sha256(self):
        case = self.repo.case(units=["unit.s"], link=False)
        directory = self.work / "cases" / case.name / "obj"
        directory.mkdir(parents=True)
        (directory / "unit.o").write_bytes(b"\x7fELF")
        record = self.evaluate(case, self.all_rows(case), self.audit_logs(case))
        self.assertEqual(record["steps"][0]["outputs"], {"obj/unit.o": hashlib.sha256(b"\x7fELF").hexdigest()})
        self.assertEqual(record["sources"],
                         {"src/unit.s": hashlib.sha256((self.repo.tests / "unit.s").read_bytes()).hexdigest()})
        self.assertEqual(record["steps"][1]["listing"], "obj/unit.o.dis")
        self.assertNotIn("stdout", record["steps"][1])


class ResultsTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.work = Path(directory.name)
        self.plan = b'{"schema": "plan"}'

    def results(self, **fields):
        document = {"schema": lane.RESULT_SCHEMA, "plan_sha256": hashlib.sha256(self.plan).hexdigest(),
                    "complete": True, "cases": {"probe": [row("run")]}, **fields}
        (self.work / "results.json").write_text(json.dumps(document))
        return lane.read_results(self.work, self.plan)

    def test_complete_results_of_this_plan_are_read(self):
        self.assertEqual(self.results(), ({"probe": [row("run")]}, None))

    def test_results_of_another_plan_or_of_another_shape_are_refused(self):
        refused = ({}, "the results do not belong to this plan")
        self.assertEqual(self.results(plan_sha256="0" * 64), refused)
        self.assertEqual(self.results(schema="other"), refused)
        self.assertEqual(self.results(cases={"probe": [{"id": "run"}]}), refused)
        self.assertEqual(self.results(cases={"probe": [{**row("run"), "timed_out": "no"}]}), refused)

    def test_partial_or_missing_results_are_a_failure(self):
        self.assertEqual(self.results(complete=False), ({"probe": [row("run")]}, "the guest stopped early"))
        (self.work / "results.json").unlink()
        self.assertEqual(lane.read_results(self.work, self.plan), ({}, "the guest wrote no results"))


class AuditTest(unittest.TestCase):
    def unit(self, norvc):
        return lane.Unit(Path("unit.s"), "s", None, "gnu", (), True, norvc)

    def audit(self, listing, norvc=False, arch=GCC_ARCH):
        return lane.audit_object("obj/unit.o", self.unit(norvc), listing, attributes(arch))

    def offenses(self, listing, norvc=False):
        return [(item["name"], item["address"], item["kind"]) for item in self.audit(listing, norvc)["offenses"]]

    def test_the_listing_keeps_addresses_sections_and_symbols(self):
        entries = lane.parse_listing(MIXED_LISTING)
        self.assertEqual(entries[5], {"section": ".text", "symbol": "f", "address": "0xc",
                                      "encoding": "000080e7", "name": "jalr",
                                      "operands": "ra,0(ra) # 8 <f+0x8>"})
        self.assertEqual(entries[-2], {"section": ".text.other", "symbol": "h", "address": "0x0",
                                       "encoding": "", "name": "...", "operands": ""})
        self.assertEqual(entries[-1]["address"], "0x8")

    def test_the_offenses_of_the_norvc_check_unit_are_reported_with_addresses(self):
        self.assertEqual(self.offenses(NORVC_LISTING, norvc=True), [
            (".insn", "0x4", "undecoded"), ("clz", "0x6", "extension"), ("vsetvli", "0xa", "extension")])

    def test_rv64gc_instructions_pass_and_data_zbb_and_zero_bytes_do_not(self):
        self.assertEqual(self.offenses(MIXED_LISTING), [
            (".word", "0x1c", "undecoded"), ("clz", "0x20", "extension"), (".word", "0x28", "undecoded"),
            ("...", "0x0", "zero-fill")])
        audit = self.audit(MIXED_LISTING)
        self.assertEqual((audit["instruction_count"], audit["compressed_count"]), (25, 8))
        self.assertEqual(audit["compressed"], "allowed")

    def test_a_word_the_disassembler_cannot_decode_is_an_offense(self):
        self.assertEqual(self.offenses(LLVM_UNDECODED), [(".insn", "0x20", "undecoded")])

    def test_a_16_bit_instruction_is_an_offense_only_in_a_norvc_unit(self):
        line = "   4:\t4505                \tc.li\ta0,1"
        self.assertEqual(self.offenses(line), [])
        self.assertEqual(self.offenses(line, norvc=True), [("c.li", "0x4", "compressed")])
        self.assertEqual(self.audit(line, norvc=True)["compressed"], "forbidden")

    def test_compressed_instructions_outside_rv64c_are_offenses(self):
        line = "   4:\t8100                \tc.lbu\ta0,0(a0)"
        self.assertEqual(self.offenses(line), [("c.lbu", "0x4", "extension")])

    def test_atomic_ordering_suffixes_belong_to_their_instruction(self):
        lines = "\n".join(f"   0:\t1405a52f          \t{name}\ta0,(a1)" for name in (
            "lr.w.aq", "sc.d.rl", "amoswap.w.aqrl", "amomaxu.d"))
        self.assertEqual(self.offenses(lines), [])
        self.assertEqual(self.offenses("   0:\t1405a52f          \tamocas.w.aq\ta0,a1,(a2)"),
                         [("amocas.w.aq", "0x0", "extension")])

    def test_an_unreadable_line_or_another_width_is_an_offense(self):
        self.assertEqual(self.offenses("garbage that objdump never prints"), [("?", "0x0", "unparsed")])
        self.assertEqual(self.offenses("   0:\t0000001f0000          \taddi\ta0,a0,1"),
                         [("addi", "0x0", "encoding")])

    def test_the_arch_attribute_names_only_rv64gc_extensions(self):
        for arch in (GNU_ARCH, LLVM_ARCH, GCC_ARCH, 'Tag_RISCV_arch: "rv64imafdc"',
                     'Tag_RISCV_arch: "rv64gc"'):
            with self.subTest(arch=arch):
                self.assertEqual(lane.audit_attributes(attributes(arch))[1], [])
        self.assertEqual([item["name"] for item in lane.audit_attributes(
            attributes('Tag_RISCV_arch: "rv64i2p1_m2p0_c2p0_zbb1p0_zve32x1p0"'))[1]], ["zbb", "zve32x"])
        self.assertEqual([item["name"] for item in lane.audit_attributes(
            attributes('Tag_RISCV_arch: "rv64gcv"'))[1]], ["v"])
        self.assertEqual([item["name"] for item in lane.audit_attributes(
            attributes('Tag_RISCV_arch: "rv32imac"'))[1]], ["rv32imac"])
        self.assertEqual(lane.audit_attributes("Attribute Section: riscv\n")[1][0]["name"], "Tag_RISCV_arch")


class GuestTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.base = Path(directory.name)
        (self.base / "cases" / "probe" / "log").mkdir(parents=True)

    def execute(self, argv, timeout=30):
        plan_step = {"id": "run", "argv": argv, "timeout": timeout,
                     "stdout": "log/01.out", "stderr": "log/01.err"}
        return lane.execute(plan_step, self.base / "cases" / "probe")

    def test_an_exit_status_and_both_streams_are_recorded(self):
        result = self.execute(["sh", "-c", "echo out; echo err >&2; exit 3"])
        self.assertEqual((result["exit"], result["signal"], result["status"]), (3, None, 3))
        self.assertEqual((self.base / "cases/probe/log/01.out").read_text(), "out\n")
        self.assertEqual((self.base / "cases/probe/log/01.err").read_text(), "err\n")

    def test_a_signal_is_recorded_apart_from_its_shell_status(self):
        result = self.execute(["sh", "-c", "kill -TRAP $$"])
        self.assertEqual((result["exit"], result["signal"], result["status"]), (None, 5, 133))
        self.assertFalse(lane.succeeded(result))

    def test_a_timeout_kills_the_step(self):
        start = time.monotonic()
        result = self.execute(["sleep", "30"], timeout=0.2)
        self.assertLess(time.monotonic() - start, 10)
        self.assertEqual((result["timed_out"], result["signal"]), (True, 9))
        self.assertFalse(lane.succeeded(result))

    def test_a_missing_tool_is_recorded_without_a_status(self):
        result = self.execute(["evocc-riscv64-lane-no-such-tool"])
        self.assertEqual((result["missing_tool"], result["exit"], result["status"]), (True, None, None))

    def test_the_guest_stops_each_case_at_its_first_failure(self):
        (self.base / "cases" / "second" / "log").mkdir(parents=True)

        def plan_step(index, code):
            return {"id": f"s{index}", "argv": ["sh", "-c", f"exit {code}"], "timeout": 30,
                    "stdout": f"log/{index}.out", "stderr": f"log/{index}.err"}

        plan = {"schema": lane.PLAN_SCHEMA, "cases": [
            {"name": "probe", "directory": "cases/probe",
             "steps": [plan_step(1, 0), plan_step(2, 1), plan_step(3, 0)]},
            {"name": "second", "directory": "cases/second", "steps": [plan_step(1, 0)]}]}
        raw = json.dumps(plan).encode()
        (self.base / "plan.json").write_bytes(raw)
        self.assertEqual(lane.guest(self.base / "plan.json"), 0)
        results = json.loads((self.base / "results.json").read_text())
        self.assertEqual(results["plan_sha256"], hashlib.sha256(raw).hexdigest())
        self.assertTrue(results["complete"])
        self.assertEqual([item["exit"] for item in results["cases"]["probe"]], [0, 1])
        self.assertEqual([item["exit"] for item in results["cases"]["second"]], [0])

    def test_the_guest_refuses_another_plan(self):
        (self.base / "plan.json").write_text('{"schema": "other", "cases": []}')
        with contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(lane.guest(self.base / "plan.json"), 1)
        self.assertFalse((self.base / "results.json").exists())


Usage = collections.namedtuple("Usage", "total used free")


class RunTest(unittest.TestCase):
    """The host flow from manifest to records, with a fake container."""

    def setUp(self):
        self.repo = Repository(self)
        self.repo.write("main.c", "int main(void) { return 0; }\n")
        self.repo.write("trap.s", "\t.option norvc\n\tebreak\n")
        self.manifest = self.repo.manifest([
            {"name": "hello", "units": ["main.c"], "expect": {"stdout": "hello\n"}},
            {"name": "trap", "units": ["trap.s"], "expect": {"signal": "SIGTRAP"}}])
        self.calls = []
        self.digest = lane.IMAGE_DIGEST
        self.container = self.guest
        self.free = 100 * 1024 ** 3

    def guest(self, argv):
        """Leave the rows and files the real guest would write."""
        work = Path(argv[argv.index("-v") + 1].rsplit(":", 1)[0])
        raw = (work / "plan.json").read_bytes()
        plan = json.loads(raw)
        cases = {}
        for case in plan["cases"]:
            directory = work / case["directory"]
            rows = cases[case["name"]] = []
            for item in case["steps"]:
                trap = case["name"] == "trap" and item["id"] == "run"
                rows.append(row(item["id"], signal=5 if trap else None))
                output = b""
                if item["id"] == "run" and case["name"] == "hello":
                    output = b"hello\n"
                elif item["id"].startswith("attributes:"):
                    output = attributes(GCC_ARCH).encode()
                (directory / item["stdout"]).write_bytes(output)
                (directory / item["stderr"]).write_bytes(b"")
        results = {"schema": lane.RESULT_SCHEMA, "plan_sha256": hashlib.sha256(raw).hexdigest(),
                   "complete": True, "cases": cases}
        (work / "results.json").write_text(json.dumps(results))
        return subprocess.CompletedProcess(argv, 0, "", "")

    def fake_run(self, argv, **options):
        self.calls.append(argv)
        if argv[1:3] == ["image", "inspect"]:
            digest = [{"configuration": {"descriptor": {"digest": self.digest}}}]
            return subprocess.CompletedProcess(argv, 0, json.dumps(digest), "")
        if argv[1] == "run":
            return self.container(argv)
        return subprocess.CompletedProcess(argv, 0, "", "")

    def run_lane(self):
        output, errors = io.StringIO(), io.StringIO()
        with mock.patch.object(lane.subprocess, "run", self.fake_run), \
                mock.patch.object(lane.shutil, "disk_usage", lambda path: Usage(0, 0, self.free)), \
                contextlib.redirect_stdout(output), contextlib.redirect_stderr(errors):
            status = lane.run(self.manifest, None, self.repo.root)
        return status, [json.loads(line) for line in output.getvalue().splitlines()], errors.getvalue()

    def test_one_record_per_case_in_manifest_order_and_exit_0_when_all_pass(self):
        status, records, errors = self.run_lane()
        self.assertEqual(status, 0)
        self.assertEqual([(item["case"], item["pass"]) for item in records], [("hello", True), ("trap", True)])
        self.assertEqual(records[1]["steps"][-1]["signal"], "SIGTRAP")
        self.assertIn("2 of 2 cases passed", errors)
        work = self.repo.root / "target" / "riscv64-lane" / "lane"
        self.assertEqual(self.calls[1][self.calls[1].index("-v") + 1], f"{work}:/work")

    def test_another_image_digest_runs_nothing_and_fails_every_case(self):
        self.digest = "sha256:" + "0" * 64
        status, records, _ = self.run_lane()
        self.assertEqual(status, 1)
        self.assertEqual([call[1] for call in self.calls], ["image"])
        self.assertTrue(all(not item["pass"] and "not the pinned" in item["failures"][0] for item in records))

    def test_a_container_failure_or_timeout_fails_every_case(self):
        def broken(argv):
            return subprocess.CompletedProcess(argv, 125, "", "VM failed to start")

        def slow(argv):
            raise subprocess.TimeoutExpired(argv, 1)

        def absent(argv):
            raise FileNotFoundError(argv[0])

        for container, reason in ((broken, "container run exited 125: VM failed to start"),
                                  (slow, "container run timed out after"),
                                  (absent, "is missing")):
            with self.subTest(reason=reason):
                self.container = container
                status, records, _ = self.run_lane()
                self.assertEqual(status, 1)
                self.assertTrue(all(not item["pass"] and reason in item["failures"][0] for item in records))

    def test_low_free_disk_runs_nothing(self):
        self.free = 10 * 1024 ** 3
        status, records, _ = self.run_lane()
        self.assertEqual(status, 1)
        self.assertEqual(self.calls, [])
        self.assertIn("below 25 GiB", records[0]["failures"][0])

    def test_the_command_line_exits_2_for_a_manifest_outside_the_repository(self):
        with contextlib.redirect_stderr(io.StringIO()) as errors:
            self.assertEqual(lane.main(["run", str(self.manifest)]), 2)
        self.assertIn("outside", errors.getvalue())

    def test_help_prints_the_manifest_fields_and_exits_0(self):
        with contextlib.redirect_stdout(io.StringIO()) as output, self.assertRaises(SystemExit) as caught:
            lane.main(["run", "--help"])
        self.assertEqual(caught.exception.code, 0)
        self.assertIn("failing_step", output.getvalue())


if __name__ == "__main__":
    unittest.main()
