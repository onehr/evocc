"""The direct builds for RISC-V64 must read a build log the way the build meant
it, build the scripts that the container runs, and leave the AArch64 rungs as
they were.

No test starts a container. The container call is replaced where a test needs
the result of a run.
"""

from __future__ import annotations

import contextlib
import importlib.util
import io
import json
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile
import types
import unittest
from unittest import mock

LADDER = Path(__file__).resolve().parents[1]


def load(name: str, file: str):
    spec = importlib.util.spec_from_file_location(name, LADDER / file)
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


ladder = load("ladder_subject", "subject.py")
# The lane loads the module of the direct builds itself.
direct = ladder.riscv64_direct
e0 = load("ladder_e0", "e0.py")

DRIVER = "evocc --target=riscv64-unknown-linux-gnu"

MAKE_LOG = f"""\
make[1]: Entering directory '/work/src/lua-5.5.1/src'
{DRIVER} -std=gnu99 -O2 -Wall -Wextra -DLUA_USE_LINUX    -c -o lapi.o lapi.c
ar rcu liblua.a lapi.o
{DRIVER} -std=gnu99 -o lua   lua.o liblua.a -lm -Wl,-E -ldl
make[1]: Leaving directory '/work/src/lua-5.5.1/src'
+ make -C ../lua-5.5.1-tests/libs 'CC=evocc --target=riscv64-unknown-linux-gnu' LUA_DIR=../../lua-5.5.1/src
make: Entering directory '/work/src/lua-5.5.1-tests/libs'
{DRIVER} -O2 -fPIC -c -o lib1.o lib1.c
make: Leaving directory '/work/src/lua-5.5.1-tests/libs'
"""


class CommandsOf(unittest.TestCase):
    def test_a_command_is_read_with_the_directory_make_announced(self) -> None:
        commands = direct.commands_of(MAKE_LOG)
        self.assertEqual([command["directory"] for command in commands],
                         ["/work/src/lua-5.5.1/src", "/work/src/lua-5.5.1/src",
                          "/work/src/lua-5.5.1-tests/libs"])
        self.assertEqual(commands[0]["argv"][:3], ["evocc", "--target=riscv64-unknown-linux-gnu", "-std=gnu99"])

    def test_the_trace_of_a_shell_and_a_prefixed_command_are_read(self) -> None:
        log = (". ./.tclenv.sh || exit $?; evocc --target=riscv64-unknown-linux-gnu -O2 -c a.c -o a.o\n"
               "+ evocc --target=riscv64-unknown-linux-gnu -std=c89 -c tests/x.c -o tests/x.o\n"
               "++ CC_FOR_BUILD=cc evocc -c y.c\n"
               "+ make CC='evocc --target=riscv64-unknown-linux-gnu' all\n"
               "note: evocc is mentioned here\n")
        commands = direct.commands_of(log)
        self.assertEqual([command["argv"][-1] for command in commands], ["a.o", "tests/x.o", "y.c"])

    def test_a_make_that_runs_another_compiler_is_not_counted(self) -> None:
        log = "riscv64-linux-gnu-gcc-14 -c -o z.o z.c\nar rcs libz.a z.o\n"
        self.assertEqual(direct.commands_of(log), [])


SQLITE_LOG = (". ./.tclenv.sh || exit $?; evocc --target=riscv64-unknown-linux-gnu -DNDEBUG -fPIC -g -O2 \\\n"
              "\t-DSQLITE_TEST=1 -I. \\\n"
              "\t-o testfixture /work/src/s/src/test1.c /work/src/s/src/test2.c \\\n"
              "\t$TCL_LIB_SPEC $TCL_INCLUDE_SPEC $TCL_LIBS \\\n"
              "\t-Wl,-rpath,/usr/local/lib  -lm  -lz   -L/work/harness/zlib/lib\n"
              "warning: option `-g` is not supported and has no effect\n")


class LogicalLines(unittest.TestCase):
    def test_a_recipe_that_make_prints_on_several_lines_is_one_command(self) -> None:
        self.assertEqual(len(direct.logical_lines(SQLITE_LOG)), 2)
        commands = direct.commands_of(SQLITE_LOG)
        self.assertEqual(len(commands), 1)
        self.assertEqual(commands[0]["argv"][0], "evocc")
        self.assertIn("$TCL_INCLUDE_SPEC", commands[0]["argv"])

    def test_the_units_of_that_command_keep_the_include_variable_and_drop_the_library_variables(self) -> None:
        units = direct.unit_commands(direct.commands_of(SQLITE_LOG), "s")
        self.assertEqual([unit["source"] for unit in units],
                         ["/work/src/s/src/test1.c", "/work/src/s/src/test2.c"])
        self.assertEqual(units[0]["flags"], ["evocc", "--target=riscv64-unknown-linux-gnu", "-DNDEBUG", "-fPIC",
                                             "-g", "-O2", "-DSQLITE_TEST=1", "-I.", "$TCL_INCLUDE_SPEC"])

    def test_a_variable_stays_a_variable_in_the_shell_text_and_other_words_are_quoted(self) -> None:
        self.assertEqual(direct.shell_word("$TCL_INCLUDE_SPEC"), "$TCL_INCLUDE_SPEC")
        self.assertEqual(direct.shell_word("${CFLAGS}"), "${CFLAGS}")
        self.assertEqual(direct.shell_word("-DNAME=a b"), "'-DNAME=a b'")
        self.assertEqual(direct.shell_word("-O2"), "-O2")


class UnitCommands(unittest.TestCase):
    def units(self, argv: str, directory: str = "") -> list[dict]:
        return direct.unit_commands([{"directory": directory, "argv": shlex.split(argv)}], "tree")

    def test_one_command_that_compiles_and_links_gives_one_unit_for_each_source(self) -> None:
        units = self.units(f"{DRIVER} -O2 -DNDEBUG -I. -include ./cJSON.h cJSON.c test.c -o cJSON_test -lm -Wl,-E")
        self.assertEqual([unit["source"] for unit in units], ["cJSON.c", "test.c"])
        for unit in units:
            self.assertEqual(unit["flags"], ["evocc", "--target=riscv64-unknown-linux-gnu", "-O2", "-DNDEBUG",
                                             "-I.", "-include", "./cJSON.h"])
            self.assertIsNone(unit["built"])

    def test_a_unit_keeps_its_options_and_drops_what_only_a_link_or_a_dependency_file_needs(self) -> None:
        units = self.units(f"{DRIVER} -fPIC -shared -static -MD -MF dep/x.d -MT x.o -L. -lz x.o -std=c99 "
                           "-D VALUE=3 -isystem /usr/include/z -c -o x.o x.c")
        self.assertEqual(len(units), 1)
        self.assertEqual(units[0]["flags"], ["evocc", "--target=riscv64-unknown-linux-gnu", "-fPIC", "-std=c99",
                                             "-D", "VALUE=3", "-isystem", "/usr/include/z"])
        self.assertEqual(units[0]["built"], "x.o")

    def test_a_link_without_sources_gives_no_unit(self) -> None:
        self.assertEqual(self.units(f"{DRIVER} -o lua lua.o liblua.a -lm"), [])

    def test_a_source_named_in_a_define_is_not_a_unit(self) -> None:
        units = self.units(f"{DRIVER} -DSOURCE=main.c -c a.c -o a.o")
        self.assertEqual([unit["source"] for unit in units], ["a.c"])


class SuiteSummary(unittest.TestCase):
    def test_unity_programs_tests_failures_and_ignored_tests_are_added(self) -> None:
        log = "a: 15 Tests 0 Failures 0 Ignored \nOK\nb: 6 Tests 1 Failures 1 Ignored\nFAIL\n"
        summary = direct.suite_summary(log)
        self.assertEqual((summary["unityPrograms"], summary["unityTests"], summary["unityFailures"],
                          summary["unityIgnored"]), (2, 21, 1, 1))

    def test_the_last_json_line_is_the_verdict_and_markers_are_named(self) -> None:
        log = 'noise\n{"passed": false}\n{"errors": 0, "jobs": 1238, "passed": true, "tests": 329803}\nfinal OK !!!\n'
        summary = direct.suite_summary(log)
        self.assertEqual(summary["verdict"]["tests"], 329803)
        self.assertEqual(summary["markers"], ["final OK"])

    def test_a_log_without_counts_has_an_empty_summary(self) -> None:
        self.assertEqual(direct.suite_summary("make: Nothing to be done\n"), {})


class PhaseScript(unittest.TestCase):
    def script(self, **fields) -> str:
        build = fields.pop("build", "make CC=\"$CC -std=c89\" all")
        spec = direct.Direct(build=build, test=fields.pop("test", "make test"), **fields)
        return direct.phase_script(spec, "cJSON-1.7.19", DRIVER)

    def test_the_script_sets_up_the_root_before_the_compiler_runs(self) -> None:
        script = self.script(shims=("errno", "readline"))
        self.assertIn("LANE_SHIMS='errno readline'", script)
        self.assertLess(script.index("/opt/lane/environment.sh"), script.index("export CC="))
        self.assertIn(f"export CC={shlex.quote(DRIVER)}", script)

    def test_the_build_is_traced_and_runs_in_its_tree_and_the_test_only_after_a_good_build(self) -> None:
        script = self.script()
        self.assertIn("cd /work/src/cJSON-1.7.19", script)
        self.assertIn("( set -x\nmake CC=\"$CC -std=c89\" all\n)", script)
        self.assertLess(script.index("build-status"), script.index("test-status"))
        self.assertIn('if [ $s -eq 0 ]; then', script)

    def test_the_preparation_runs_once_for_both_builds(self) -> None:
        script = self.script(prepare="cd tcl && make")
        self.assertIn("if [ ! -e /work/harness/.prepared ]; then", script)
        self.assertIn("touch /work/harness/.prepared", script)
        self.assertNotIn(".prepared", self.script())

    def test_the_script_is_valid_shell(self) -> None:
        script = self.script(prepare="cd tcl && make", shims=("errno",))
        checked = subprocess.run(["sh", "-n"], input=script, text=True, capture_output=True)
        self.assertEqual(checked.returncode, 0, checked.stderr)


class RunsAndReceipts(unittest.TestCase):
    def test_the_status_file_is_read_as_keys_and_values(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "status"
            path.write_text("build-status=0\ntest-status=3\nbuild-seconds=12\n")
            self.assertEqual(direct.read_status(path), {"build-status": "0", "test-status": "3",
                                                         "build-seconds": "12"})
            self.assertEqual(direct.read_status(Path(tmp) / "absent"), {})

    def test_an_archive_that_does_not_match_its_pin_is_refused(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            pinned = Path(tmp)
            (pinned / "x").mkdir()
            (pinned / "x" / "x.tar.gz").write_bytes(b"not the release")
            with mock.patch.object(direct, "PINNED", pinned):
                with self.assertRaises(SystemExit) as raised:
                    direct.pinned(direct.Archive("x/x.tar.gz", "0" * 64, "x"))
                self.assertIn("does not match the pin", str(raised.exception))
                with self.assertRaises(SystemExit) as raised:
                    direct.pinned(direct.Archive("x/absent.tar.gz", "0" * 64, "x"))
                self.assertIn("missing", str(raised.exception))

    def test_a_run_below_the_disk_floor_starts_nothing(self) -> None:
        low = mock.Mock(free=direct.MIN_FREE_BYTES - 1)
        with mock.patch.object(direct.shutil, "disk_usage", return_value=low):
            with self.assertRaises(SystemExit) as raised:
                direct.require_free_space()
        self.assertIn("below 25 GiB", str(raised.exception))

    def test_the_cross_build_is_told_the_revision_it_builds(self) -> None:
        answers = {"rev-parse": "0123456789ab\n", "log": "2026-10-31\n"}

        def git(argv, **_):
            self.assertEqual(argv[:3], ["git", "-C", str(direct.ROOT)])
            return subprocess.CompletedProcess(argv, 0, answers[argv[3]], "")

        with mock.patch.object(direct, "run", side_effect=git), \
                mock.patch.object(direct, "linker_wrapper", return_value=Path("/linker")):
            environment = direct.build_environment()
        self.assertEqual(environment["EVOCC_BUILD_COMMIT"], "0123456789ab")
        self.assertEqual(environment["EVOCC_BUILD_DATE"], "2026-10-31")
        self.assertEqual(environment["CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER"], "/linker")

    def test_the_container_gets_the_capability_for_binfmt_and_no_network(self) -> None:
        seen = {}

        def capture(argv, **_):
            seen["argv"] = argv
            return subprocess.CompletedProcess(argv, 0, "", "")

        mounts = {Path("/host/a"): ("/work/a", True), Path("/host/b"): ("/work/b", False)}
        with mock.patch.object(direct, "run", side_effect=capture):
            direct.container_run(mounts, "/work/b/run.sh", cpus=3, memory="6G", timeout=9)
        argv = seen["argv"]
        self.assertEqual(argv[:3], [direct.CONTAINER, "run", "--rm"])
        self.assertIn("CAP_SYS_ADMIN", argv)
        self.assertEqual(argv[argv.index("--network") + 1], "none")
        self.assertEqual(argv[argv.index("--cpus") + 1], "3")
        self.assertIn("/host/a:/work/a:ro", argv)
        self.assertIn("/host/b:/work/b", argv)
        self.assertEqual(argv[-3:], [direct.IMAGE, "sh", "/work/b/run.sh"])

    def test_a_receipt_is_written_for_a_pass_only(self) -> None:
        subject = mock.Mock()
        subject.name = "probe"
        good = {"run": "20261031T000000Z", "audit": {"totals": {"offenses": 0, "failed_commands": 0,
                                                                 "producers": {"evocc": 3}, "objects": 3}},
                "units": {"sources": 3, "files": ["a.c"]}, "reference": {"passed": True}}
        bad = json.loads(json.dumps(good))
        bad["audit"]["totals"]["producers"] = {"evocc": 2, "gcc": 1}
        for receipt, passed, written in ((good, True, True), (bad, True, False), (good, False, False)):
            with self.subTest(receipt=receipt is good, passed=passed), tempfile.TemporaryDirectory() as tmp:
                args = mock.Mock(write_receipt=True, keep=False)
                with mock.patch.object(direct, "RECEIPTS", Path(tmp)), mock.patch.object(direct, "ROOT", Path(tmp)):
                    run_dir = Path(tmp) / "run"
                    run_dir.mkdir()
                    with contextlib.redirect_stdout(io.StringIO()):
                        result = direct.finish(subject, dict(receipt), run_dir, passed, args)
                    self.assertEqual(result["passed"], written)
                    self.assertEqual(any(Path(tmp).glob("riscv64-ladder-probe-*")), written)
                    self.assertEqual(run_dir.exists(), not written)


class Aarch64RungsAreUnchanged(unittest.TestCase):
    ADAPTERS = ("zlib", "cjson", "lua", "sqlite")

    def adapter(self, name: str):
        return load(f"adapter_{name}", f"{name}.py")

    def test_a_link_mode_adds_its_options_to_the_compiler_command_of_both_builds(self) -> None:
        base = f"{direct.EVOCC_CC}"
        self.assertEqual(direct.command(base, types.SimpleNamespace()), base)
        self.assertEqual(direct.command(base, types.SimpleNamespace(link_mode=None)), base)
        for mode, options in (("static", "-static"), ("pie", "-pie"), ("shared", "-fPIC -pie")):
            args = types.SimpleNamespace(link_mode=mode)
            self.assertEqual(direct.command(base, args), f"{base} {options}")
            self.assertEqual(direct.command(direct.REFERENCE_CC, args), f"{direct.REFERENCE_CC} {options}")

    def test_a_subject_other_than_ctest_has_no_shared_object_mode(self) -> None:
        subject = types.SimpleNamespace(name="zlib", direct=direct.Direct(build="true", test="true"))
        with self.assertRaises(SystemExit) as stop:
            direct.measure(subject, types.SimpleNamespace(link_mode="shared"))
        self.assertIn("no shared-object form", str(stop.exception))

    def test_a_build_that_links_shared_objects_refuses_the_static_mode(self) -> None:
        subject = types.SimpleNamespace(
            name="lua", direct=direct.Direct(build="true", test="true", static=False)
        )
        with self.assertRaises(SystemExit) as stop:
            direct.measure(subject, types.SimpleNamespace(link_mode="static"))
        self.assertIn("links shared objects", str(stop.exception))

    def test_the_default_target_is_aarch64_and_names_no_direct_build(self) -> None:
        subject = ladder.Subject(name="probe", rung="E0", pin="", url="", sha256="", tree="t",
                                 build="true", test="true", relink="true")
        self.assertIsNone(subject.direct)
        parser = ladder.argparse.ArgumentParser()
        direct.add_arguments(parser)
        self.assertEqual(parser.parse_args([]).target, "aarch64-unknown-linux-gnu")

    def test_a_subject_without_a_direct_build_is_refused_for_riscv64(self) -> None:
        subject = ladder.Subject(name="probe", rung="E0", pin="", url="", sha256="", tree="t",
                                 build="true", test="true", relink="true")
        with mock.patch.object(ladder, "measure") as aarch64, self.assertRaises(SystemExit) as raised:
            ladder.main(subject, ["--target", "riscv64-unknown-linux-gnu"])
        self.assertIn("no direct build", str(raised.exception))
        aarch64.assert_not_called()

    def test_the_aarch64_path_runs_the_old_measurement_only(self) -> None:
        subject = ladder.Subject(name="probe", rung="E0", pin="", url="", sha256="", tree="t",
                                 build="true", test="true", relink="true", direct=direct.Direct("true", "true"))
        with mock.patch.object(ladder, "measure") as aarch64, mock.patch.object(direct, "measure") as riscv64:
            self.assertEqual(ladder.main(subject, []), 0)
        aarch64.assert_called_once()
        riscv64.assert_not_called()

    def test_the_riscv64_path_runs_the_direct_measurement_only(self) -> None:
        subject = ladder.Subject(name="probe", rung="E0", pin="", url="", sha256="", tree="t",
                                 build="true", test="true", relink="true", direct=direct.Direct("true", "true"))
        with mock.patch.object(ladder, "measure") as aarch64, \
                mock.patch.object(direct, "measure", return_value={"passed": True}) as riscv64:
            self.assertEqual(ladder.main(subject, ["--target", "riscv64-unknown-linux-gnu"]), 0)
        riscv64.assert_called_once()
        aarch64.assert_not_called()

    def test_every_adapter_names_its_direct_build_with_a_driver_variable(self) -> None:
        for name in self.ADAPTERS:
            with self.subTest(adapter=name):
                module = self.adapter(name)
                subject = getattr(module, name.upper())
                # Each adapter loads a copy of the lane, so the class is compared by name.
                self.assertEqual(type(subject.direct).__name__, "Direct")
                self.assertIn("$CC", subject.direct.build)
                self.assertTrue(subject.direct.test)

    def test_the_aarch64_commands_of_the_adapters_do_not_name_the_riscv64_target(self) -> None:
        for name in self.ADAPTERS:
            with self.subTest(adapter=name):
                subject = getattr(self.adapter(name), name.upper())
                for command in (subject.build, subject.test, subject.relink, subject.configure):
                    self.assertNotIn("riscv64", command)

    def test_the_target_option_selects_the_riscv64_rung_of_the_e0_lane_only_for_ctest(self) -> None:
        with mock.patch.object(sys, "argv", ["e0.py", "--target", "riscv64-unknown-linux-gnu", "--suite", "torture"]):
            with self.assertRaises(SystemExit) as raised:
                e0.main()
        self.assertEqual(raised.exception.code, 2)

    def test_the_command_line_selects_riscv64_in_both_spellings(self) -> None:
        self.assertTrue(ladder.selects_riscv64(["--target", "riscv64-unknown-linux-gnu"]))
        self.assertTrue(ladder.selects_riscv64(["--target=riscv64-unknown-linux-gnu"]))
        self.assertFalse(ladder.selects_riscv64(["--target", "aarch64-unknown-linux-gnu"]))
        self.assertFalse(ladder.selects_riscv64([]))


class X86_64Lane(unittest.TestCase):
    lane = direct.X86_64

    def test_the_lane_runs_the_amd64_image_and_needs_no_emulator_capability(self) -> None:
        seen = {}

        def capture(argv, **_):
            seen["argv"] = argv
            return subprocess.CompletedProcess(argv, 0, "", "")

        with mock.patch.object(direct, "run", side_effect=capture):
            direct.container_run({Path("/host/a"): ("/work/a", True)}, "/work/a/run.sh", cpus=2, memory="4G",
                                 timeout=9, lane=self.lane)
        argv = seen["argv"]
        self.assertEqual(argv[argv.index("--platform") + 1], "linux/amd64")
        self.assertNotIn("--cap-add", argv)
        self.assertEqual(argv[-3:], ["evo-nexlab-amd64:sealed", "sh", "/work/a/run.sh"])

    def test_the_lane_has_its_own_target_compiler_sysroot_and_receipts(self) -> None:
        self.assertEqual(self.lane.evocc_cc, "evocc --target=x86_64-unknown-linux-gnu")
        self.assertEqual(self.lane.reference_cc, "gcc-14")
        self.assertEqual(self.lane.sysroot.name, "x86_64-unknown-linux-gnu")
        self.assertTrue(self.lane.sysroot_contract.is_file())
        self.assertEqual(direct.LANES[self.lane.target], self.lane)
        self.assertEqual(direct.lane_of(types.SimpleNamespace(target=self.lane.target)), self.lane)
        self.assertEqual(direct.lane_of(types.SimpleNamespace()), direct.RISCV64)

    def test_the_container_gets_the_environment_and_the_audit_tool_of_the_lane(self) -> None:
        mounts = direct.base_mounts(Path("/bin/evocc"), self.lane)
        self.assertEqual(mounts[direct.HERE / "x86_64_root"], ("/opt/lane", True))
        self.assertEqual(mounts[self.lane.sysroot], ("/opt/evocc/sysroot/x86_64-unknown-linux-gnu", True))
        self.assertTrue((direct.ROOT / "tools" / self.lane.audit).is_file())
        self.assertTrue((direct.ROOT / "tools" / direct.RISCV64.audit).is_file())

    def test_the_environment_script_of_each_lane_is_valid_shell(self) -> None:
        for lane in direct.LANES.values():
            with self.subTest(lane=lane.target):
                path = direct.HERE / lane.root / "environment.sh"
                checked = subprocess.run(["sh", "-n", str(path)], capture_output=True, text=True)
                self.assertEqual(checked.returncode, 0, checked.stderr)

    def test_the_script_exports_the_harness_compiler_and_keeps_going_only_when_asked(self) -> None:
        spec = direct.Direct(build="make", test="make test")
        script = direct.phase_script(spec, "tree", "evocc", self.lane)
        self.assertIn("export HARNESS_CC=gcc-14", script)
        self.assertIn("gcc-14 --version | head -1", script)
        self.assertNotIn("MAKEFLAGS", script)
        self.assertIn("export MAKEFLAGS=k", direct.phase_script(spec, "tree", "evocc", self.lane, True))
        riscv = direct.phase_script(spec, "tree", "evocc")
        self.assertIn("export HARNESS_CC=riscv64-linux-gnu-gcc-14", riscv)
        checked = subprocess.run(["sh", "-n"], input=script, text=True, capture_output=True)
        self.assertEqual(checked.returncode, 0, checked.stderr)

    def test_a_variant_replaces_the_fields_it_names_for_its_target_only(self) -> None:
        spec = direct.Direct(build="b", test="t", shims=("errno", "readline"), notes=("riscv",),
                             variants={self.lane.target: {"shims": ("readline",), "notes": ("x86",)}})
        self.assertEqual(spec.for_lane(self.lane).shims, ("readline",))
        self.assertEqual(spec.for_lane(self.lane).notes, ("x86",))
        self.assertEqual(spec.for_lane(self.lane).build, "b")
        self.assertIs(spec.for_lane(direct.RISCV64), spec)

    def test_the_adapters_name_the_x86_64_variants_they_need(self) -> None:
        for name in ("lua", "sqlite"):
            with self.subTest(adapter=name):
                subject = getattr(load(f"adapter_x86_{name}", f"{name}.py"), name.upper())
                self.assertIn(self.lane.target, subject.direct.variants)
                for text in subject.direct.for_lane(self.lane).notes:
                    self.assertNotIn("riscv64-linux", text)
        self.assertNotIn("riscv64", load("adapter_x86_sqlite", "sqlite.py").SQLITE.direct.prepare)

    def test_a_receipt_of_the_lane_carries_its_prefix(self) -> None:
        subject = mock.Mock()
        subject.name = "probe"
        receipt = {"run": "20261101T000000Z", "linkMode": "static",
                   "audit": {"totals": {"offenses": 0, "failed_commands": 0, "producers": {"evocc": 1},
                                        "objects": 1}},
                   "units": {"sources": 1, "files": ["a.c"]}, "reference": {"passed": True}}
        with tempfile.TemporaryDirectory() as tmp:
            args = mock.Mock(write_receipt=True, keep=False)
            run_dir = Path(tmp) / "run"
            run_dir.mkdir()
            with mock.patch.object(direct, "RECEIPTS", Path(tmp)), mock.patch.object(direct, "ROOT", Path(tmp)):
                with contextlib.redirect_stdout(io.StringIO()):
                    result = direct.finish(subject, receipt, run_dir, True, args, self.lane)
            self.assertTrue(result["passed"])
            self.assertIn("direct build for x86_64-unknown-linux-gnu", result["summaryLine"])
            self.assertEqual([path.name for path in Path(tmp).glob("*-receipt.json")],
                             ["x86_64-ladder-probe-static-20261101-receipt.json"])

    def test_the_refusals_of_a_run_are_counted_by_their_first_diagnostic(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            logs = Path(tmp)
            first = "error[E2970]: x87-long-double-value-unsupported\n  --> 1.c:1:1\n"
            (logs / "a.cc").write_text(first + "error[E4009]: later\n")
            (logs / "b.cc").write_text(first)
            (logs / "c.cc").write_text("cc: internal failure\n")
            failures = {"a": "compile-fail", "b": "compile-fail", "c": "compile-fail", "d": "fail rc=1"}
            found = direct.refusals_of(logs, failures)
        self.assertEqual(found["E2970 x87-long-double-value-unsupported"], {"count": 2, "programs": ["a", "b"]})
        self.assertEqual(found["no diagnostic"], {"count": 1, "programs": ["c"]})
        self.assertEqual(len(found), 2)

    def test_a_refusal_by_name_fails_the_run_only_unless_the_run_allows_it(self) -> None:
        refusals = {"E2970 x87-long-double-value-unsupported": {"count": 1, "programs": ["00204"]},
                    "no diagnostic": {"count": 1, "programs": ["00300"]}}
        names = ["00001", "00204", "00300"]
        self.assertEqual(direct.judge(names, {}, {}, False), (True, set()))
        failures = {"00204": "compile-fail"}
        self.assertEqual(direct.judge(names, failures, refusals, True), (True, {"00204"}))
        self.assertEqual(direct.judge(names, failures, refusals, False), (False, set()))

    def test_wrong_code_and_a_refusal_without_a_code_fail_the_run_that_allows_refusals(self) -> None:
        refusals = {"E2970 x87-long-double-value-unsupported": {"count": 1, "programs": ["00204"]},
                    "no diagnostic": {"count": 1, "programs": ["00300"]}}
        names = ["00001", "00204", "00300"]
        for failures in ({"00204": "compile-fail", "00001": "fail rc=1"},
                         {"00204": "compile-fail", "00300": "compile-fail"}):
            with self.subTest(failures=failures):
                self.assertFalse(direct.judge(names, failures, refusals, True)[0])

    def test_the_note_of_a_c_testsuite_receipt_names_the_link_mode_of_its_run(self) -> None:
        self.assertEqual(set(direct.LINK_NOTES), {None, *direct.LINK_MODES, "shared"})
        self.assertIn("static", direct.LINK_NOTES["static"])
        self.assertNotIn("dynamic", direct.LINK_NOTES["static"])
        self.assertIn("PIE", direct.LINK_NOTES[None])

    def test_the_command_line_selects_the_direct_builds_in_both_spellings(self) -> None:
        for word in ("x86_64-unknown-linux-gnu", "--target=x86_64-unknown-linux-gnu", "riscv64-unknown-linux-gnu"):
            self.assertTrue(ladder.selects_direct(["--target", word] if "=" not in word else [word]))
        self.assertFalse(ladder.selects_direct(["--target", "aarch64-unknown-linux-gnu"]))
        self.assertFalse(ladder.selects_direct([]))

    def test_the_target_option_takes_both_lanes_and_the_dispatch_reaches_the_direct_build(self) -> None:
        parser = ladder.argparse.ArgumentParser()
        direct.add_arguments(parser)
        self.assertEqual(parser.parse_args(["--target", self.lane.target, "--keep-going"]).keep_going, True)
        subject = ladder.Subject(name="probe", rung="E0", pin="", url="", sha256="", tree="t",
                                 build="true", test="true", relink="true", direct=direct.Direct("true", "true"))
        with mock.patch.object(ladder, "measure") as aarch64, \
                mock.patch.object(direct, "measure", return_value={"passed": True}) as measured:
            self.assertEqual(ladder.main(subject, ["--target", self.lane.target]), 0)
        measured.assert_called_once()
        aarch64.assert_not_called()


if __name__ == "__main__":
    unittest.main()
