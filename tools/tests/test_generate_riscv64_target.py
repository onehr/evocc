"""The RISC-V64 target tables: their schema, the design facts and generation.

Each structural mutation carries its own correct digest, so a digest rejection
cannot stand in for the relationship under test.
"""

from __future__ import annotations

import importlib.util
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
GENERATOR = ROOT / "tools" / "generate-target.py"
TARGET = ROOT / "targets" / "riscv64"
GENERATED = ROOT / "crates" / "evocc-mir" / "src" / "isa" / "riscv64"

_spec = importlib.util.spec_from_file_location("generate_target_riscv64", GENERATOR)
gen = importlib.util.module_from_spec(_spec)
sys.modules[_spec.name] = gen
_spec.loader.exec_module(gen)

_helpers = importlib.util.spec_from_file_location(
    "generate_target_helpers", Path(__file__).with_name("test_generate_target.py"))
helpers = importlib.util.module_from_spec(_helpers)
_helpers.loader.exec_module(helpers)
replace_one = helpers.replace_one

ALLOCATABLE = ["a0", "a1", "a2", "a3", "a4", "a5", "a6", "a7", "t4", "t5", "t6",
               "s1", "s2", "s3", "s4", "s5", "s6", "s7", "s8", "s9", "s10", "s11"]
RESERVED = ["zero", "ra", "sp", "gp", "tp", "t0", "t1", "t2", "s0", "t3", "ft10", "ft11"]
# The b cells of design Section 4.8, and the integer Load and Store that the
# M1 scope adds.
M1_INSTRUCTIONS = {
    "Mov", "MovImm", "Load", "Store", "Binary", "BinaryImm", "FlagBinary", "WideMultiply",
    "Msub", "Madd", "CarryBinary", "AddCarryFlags", "SubCarryFlags", "TstImm", "Unary",
    "Extend", "Bfx", "Cmp", "CmpImm", "Cset", "Csel", "Bl", "Blr", "SpillStore",
    "SpillReload", "IncomingArg", "OutgoingArg", "FrameSlot", "Vector",
}
M1_TERMINATORS = {"B", "BCond", "Cb", "Tb", "Ret", "Brk"}
# The c cells that M2 adds for integer code; Asm only as barriers.
M2_INSTRUCTIONS = {
    "Atomic", "AtomicRmw", "Adrp", "AddPageOff", "Adr", "Ldp", "Stp", "MemCopy", "StackAlloc",
    "StackRelease", "FrameAddress", "Asm",
}
M2_TERMINATORS = {"Indirect", "AsmGoto"}
M3_INSTRUCTIONS = {"Floating", "FpEnvCheck", "VaSaveArea"}
M3_TERMINATORS = set()
# The forms that carry a scalar floating-point register.
FLOATING_INSTRUCTIONS = {"Floating", "Asm", "Mov", "MovImm", "Load", "Store", "Bl", "Blr", "SpillStore",
                         "SpillReload"}
FLOATING_TERMINATORS = {"Indirect", "B", "BCond", "Cb", "Tb", "Ret", "AsmGoto"}


def regfile():
    description = gen.parse_description((TARGET / "regfile").read_bytes(), "riscv64")
    gen.validate(description)
    return description


def spelled(description, numbers):
    names = {}
    for view in ("gpr64", "simd64"):
        bank = description.banks[description.views[view].bank]
        for index, name in enumerate(description.views[view].names):
            names[bank.first + index] = name
    return [names[number] for number in numbers]


class RegisterFileTest(unittest.TestCase):
    def test_the_register_file_has_the_sets_of_design_section_4_3(self):
        description = regfile()
        sets = gen.resolve_sets(description)
        self.assertEqual(spelled(description, sets["CALLER_SAVED"] + sets["CALLEE_SAVED"]), ALLOCATABLE)
        self.assertEqual(spelled(description, sets["RESERVED"]), RESERVED)
        roles = {name: spelled(description, [role.number])[0] for name, role in description.roles.items()}
        self.assertEqual(roles["SCRATCH"], "t3")
        self.assertEqual((roles["SCRATCH_UNIT"], roles["SCRATCH_WORK"]), ("t0", "t1"))
        self.assertEqual(roles["FLAGS_REGISTER"], "t2")
        self.assertEqual(roles["TRAP_REASON"], "t0")
        self.assertEqual((roles["FRAME_POINTER"], roles["LINK_REGISTER"]), ("s0", "ra"))
        self.assertEqual((roles["SIMD_SCRATCH"], roles["SIMD_SCRATCH_UNIT"]), ("ft11", "ft10"))
        self.assertEqual(spelled(description, sets["SIMD_CALLEE_SAVED"]),
                         ["fs0", "fs1"] + [f"fs{index}" for index in range(2, 12)])
        self.assertNotIn("simd128", description.views)

    def test_the_generated_register_module_is_checked_in(self):
        rendered = gen.render_mir(regfile()).encode()
        self.assertEqual(rendered, (GENERATED / "regfile.rs").read_bytes())
        self.assertIn(b"use crate::generic::register::{NamedRegisterView, RegisterBank};", rendered)

    def test_aarch64_still_requires_its_128_bit_view(self):
        source = (ROOT / "targets/aarch64/regfile").read_bytes()
        source = replace_one(source, b"view simd128 simd 128 q\n", b"")
        source = replace_one(source, b"alias simd64 simd128\n", b"")
        with self.assertRaisesRegex(gen.TargetDescriptionError, "view"):
            gen.validate(gen.parse_description(source))

    def test_a_role_register_is_never_allocatable(self):
        source = replace_one((TARGET / "regfile").read_bytes(),
                             b"set RESERVED 0 1 2 3 4 5 6 7 8 28 94 95\n",
                             b"set RESERVED 0 1 2 3 4 5 6 8 28 94 95\n")
        with self.assertRaisesRegex(gen.TargetDescriptionError, "role FLAGS_REGISTER.*reserved"):
            gen.validate(gen.parse_description(source, "riscv64"))

    def test_the_flags_and_second_work_registers_are_required_roles(self):
        for row in (b"role FLAGS_REGISTER gpr 7\n", b"role SCRATCH_WORK gpr 6\n"):
            source = replace_one((TARGET / "regfile").read_bytes(), row, b"")
            with self.assertRaisesRegex(gen.TargetDescriptionError, "missing register role"):
                gen.validate(gen.parse_description(source, "riscv64"))

    def test_the_assembly_bindings_give_the_evoir_register_primitives(self):
        primitives = (ROOT / "crates/evocc-evoir/src/assembly_riscv64_registers.rs").read_text()
        self.assertIn("Source: targets/riscv64/regfile", primitives)
        self.assertIn("GPR_BINDINGS", primitives)


class AbiTest(unittest.TestCase):
    def abi(self, source=None):
        abi = gen.parse_abi(source or (TARGET / "abi-linux").read_bytes(), "riscv64")
        return gen.abi_values(abi, regfile())

    def test_the_abi_has_the_lp64d_facts_of_design_section_3_3(self):
        values = self.abi()
        description = regfile()
        self.assertEqual(spelled(description, values["argument_banks"][0]),
                         [f"a{index}" for index in range(8)])
        self.assertEqual(spelled(description, values["argument_banks"][1]),
                         [f"fa{index}" for index in range(8)])
        # C results need a0 and a1; an internal function with more values uses a2 to a7.
        self.assertEqual(spelled(description, values["result_banks"][0]),
                         [f"a{index}" for index in range(8)])
        self.assertEqual(spelled(description, values["result_banks"][1]), ["fa0", "fa1"])
        self.assertIsNone(values["indirect_result"])
        self.assertIsNone(values["result_overflow"])
        self.assertEqual((values["stack_slot_bytes"], values["stack_alignment_bytes"]), (8, 16))
        self.assertTrue(values["stack_arguments"])
        self.assertEqual(values["frame_record_bytes"], 0)
        # The emitter saves the integer registers below the incoming stack arguments.
        self.assertEqual(values["variadic_save_bytes"], [0, 0])
        self.assertEqual((values["partially_preserved"], values["partially_preserved_bytes"]), ((), 0))
        self.assertEqual(spelled(description, values["call_clobbers"])[:4], ["ra", "t0", "t1", "t2"])

    def test_the_generated_abi_module_is_checked_in(self):
        abi = gen.parse_abi((TARGET / "abi-linux").read_bytes(), "riscv64")
        rendered = gen.render_abi(regfile(), [abi], []).encode()
        self.assertEqual(rendered, (GENERATED / "abi_tables.rs").read_bytes())
        self.assertNotIn(b"Aarch64Abi", rendered)
        # The record facts stay available to the shared scan as constants.
        self.assertIn(b"pub const LINUX_RECORD_REGISTER_BYTES: u64 = 16;\n", rendered)
        self.assertIn(b"pub const LINUX_ALIGNED_RECORD_PAIR_ROUNDING: bool = false;\n", rendered)

    def test_a_pointer_va_list_has_no_offset_facts(self):
        source = replace_one((TARGET / "abi-linux").read_bytes(), b"save-slot-bytes 8\n",
                             b"save-slot-bytes 8\nva-list stack 0\n")
        with self.assertRaisesRegex(gen.TargetDescriptionError, "va-list"):
            gen.parse_abi(source, "riscv64")

    def test_aarch64_keeps_a_positive_save_width_and_frame_record(self):
        source = (ROOT / "targets/aarch64/abi-linux").read_bytes()
        aarch64 = gen.parse_description((ROOT / "targets/aarch64/regfile").read_bytes())
        for old, new in [(b"variadic-save simd 16\n", b"variadic-save simd 0\n"),
                         (b"frame-record-bytes 16\n", b"frame-record-bytes 0\n")]:
            with self.assertRaisesRegex(gen.TargetDescriptionError, "positive"):
                gen.abi_values(gen.parse_abi(replace_one(source, old, new)), aarch64)


class ExpansionTest(unittest.TestCase):
    def decoded(self, source=None):
        return gen.riscv64.parse_expansions(source or (TARGET / "expansions").read_bytes(), regfile(),
                                            list(gen.INSTRUCTION_SHAPES), list(gen.TERMINATOR_SHAPES))

    def mutated(self, old, new):
        return replace_one((TARGET / "expansions").read_bytes(), old, new)

    def test_every_machine_form_has_one_row_in_canonical_order(self):
        decoded = self.decoded()
        self.assertEqual([row.family for row in decoded.instructions], list(gen.INSTRUCTION_SHAPES))
        self.assertEqual([row.family for row in decoded.terminators], list(gen.TERMINATOR_SHAPES))
        self.assertEqual((decoded.march, decoded.mabi, decoded.emit), ("rv64gc", "lp64d", ("i", "m", "a", "f", "d")))

    def test_m3_admits_exactly_the_forms_of_its_scope(self):
        decoded = self.decoded()
        for rows, b_forms, c_forms, d_forms, floating in [
                (decoded.instructions, M1_INSTRUCTIONS, M2_INSTRUCTIONS, M3_INSTRUCTIONS,
                 FLOATING_INSTRUCTIONS),
                (decoded.terminators, M1_TERMINATORS, M2_TERMINATORS, M3_TERMINATORS,
                 FLOATING_TERMINATORS)]:
            self.assertEqual({row.family for row in rows if row.admit != "none"},
                             b_forms | c_forms | d_forms)
            self.assertEqual({row.family for row in rows if row.admit == "floating"}, floating)
            self.assertEqual({row.family for row in rows if "b" in row.exits}, b_forms)
            self.assertTrue(c_forms <= {row.family for row in rows if "c" in row.exits})
            self.assertTrue(d_forms <= {row.family for row in rows if "d" in row.exits})
        outside = {row.family for row in decoded.instructions + decoded.terminators if row.exits == ("outside",)}
        # The last three are the x86-64 forms that place a record on the stack.
        self.assertEqual(
            outside,
            {"Aes", "IncomingAddress", "OutgoingCopy", "ArgPlacement"},
        )

    def test_scratch_never_names_the_cycle_or_flags_register(self):
        for role in (b"SCRATCH", b"FLAGS_REGISTER", b"SIMD_SCRATCH"):
            source = self.mutated(b"inst Binary exits=b admit=general scratch=SCRATCH_UNIT flags=none\n",
                                  b"inst Binary exits=b admit=general scratch=" + role + b" flags=none\n")
            with self.assertRaisesRegex(gen.TargetDescriptionError, "scratch"):
                self.decoded(source)

    def test_scratch_names_a_known_role(self):
        source = self.mutated(b"inst Bfx exits=b admit=general scratch=- flags=none\n",
                              b"inst Bfx exits=b admit=general scratch=SCRATCH_SPARE flags=none\n")
        with self.assertRaisesRegex(gen.TargetDescriptionError, "unknown role"):
            self.decoded(source)

    def test_an_outside_form_is_refused(self):
        source = self.mutated(b"inst Aes exits=outside admit=none scratch=- flags=none\n",
                              b"inst Aes exits=outside admit=general scratch=- flags=none\n")
        with self.assertRaisesRegex(gen.TargetDescriptionError, "outside"):
            self.decoded(source)

    def test_unknown_exits_and_flag_effects_are_rejected(self):
        for old, new in [(b"inst Bfx exits=b ", b"inst Bfx exits=f "),
                         (b"inst Bfx exits=b admit=general scratch=- flags=none\n",
                          b"inst Bfx exits=b admit=general scratch=- flags=write\n")]:
            with self.assertRaisesRegex(gen.TargetDescriptionError, "exit|flags"):
                self.decoded(self.mutated(old, new))

    def test_a_missing_or_reordered_family_is_rejected(self):
        row = b"inst Bfx exits=b admit=general scratch=- flags=none\n"
        with self.assertRaisesRegex(gen.TargetDescriptionError, "family"):
            self.decoded(self.mutated(row, b""))
        source = (TARGET / "expansions").read_bytes()
        moved = source.replace(row, b"", 1).replace(b"inst Extend ", row + b"inst Extend ", 1)
        with self.assertRaisesRegex(gen.TargetDescriptionError, "order"):
            self.decoded(helpers.with_valid_digest(moved))

    def test_the_generated_expansion_module_is_checked_in(self):
        rendered = gen.riscv64.render_expansions(self.decoded(), regfile(), gen.inst_pattern).encode()
        self.assertEqual(rendered, (GENERATED / "expansions.rs").read_bytes())


class EncodingTest(unittest.TestCase):
    def decoded(self, source=None):
        return gen.riscv64.parse_encodings(source or (TARGET / "encodings").read_bytes())

    def test_the_fields_have_the_rv64_ranges(self):
        rendered = gen.riscv64.render_encodings(self.decoded())
        for row in ["pub const IMMEDIATE_MIN: i64 = -2048;", "pub const IMMEDIATE_MAX: i64 = 2047;",
                    "pub const UPPER_MAX: u64 = 1048575;", "pub const BRANCH_MIN: i64 = -2048;",
                    "pub const JUMP_MAX: i64 = 524287;", "pub const SHIFT_X_MAX: u64 = 63;",
                    "pub const SHIFT_W_MAX: u64 = 31;", "pub const INSTRUCTION_SIZE: usize = 4;"]:
            self.assertIn(row, rendered)

    def test_a_field_has_its_fixed_signedness(self):
        source = replace_one((TARGET / "encodings").read_bytes(), b"field immediate signed 12\n",
                             b"field immediate unsigned 12\n")
        with self.assertRaisesRegex(gen.TargetDescriptionError, "field"):
            self.decoded(source)

    def test_the_generated_encoding_module_is_checked_in(self):
        rendered = gen.riscv64.render_encodings(self.decoded()).encode()
        self.assertEqual(rendered, (GENERATED / "encodings.rs").read_bytes())


class GenerationTest(unittest.TestCase):
    def run_generator(self, root, *arguments):
        return subprocess.run([sys.executable, root / "tools/generate-target.py", *arguments],
                              capture_output=True, text=True, timeout=60)

    def test_check_visits_both_targets_and_names_a_stale_riscv64_output(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            for name in ["tools/generate-target.py", "tools/target_description.py",
                         "tools/target_riscv64.py", "spec/evomir.md"]:
                (root / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(ROOT / name, root / name)
            for target in ["aarch64", "riscv64"]:
                shutil.copytree(ROOT / "targets" / target, root / "targets" / target)
            result = self.run_generator(root)
            self.assertEqual(result.returncode, 0, result.stderr)
            produced = sorted(path.name for path in (root / "crates/evocc-mir/src/isa/riscv64").iterdir())
            self.assertEqual(produced, ["abi_tables.rs", "encodings.rs", "expansions.rs", "regfile.rs"])
            for name in produced:
                self.assertEqual((root / "crates/evocc-mir/src/isa/riscv64" / name).read_bytes(),
                                 (GENERATED / name).read_bytes())
            primitives = "crates/evocc-evoir/src/assembly_riscv64_registers.rs"
            self.assertEqual((root / primitives).read_bytes(), (ROOT / primitives).read_bytes())
            self.assertEqual(self.run_generator(root, "--check").returncode, 0)
            stale = root / "crates/evocc-mir/src/isa/riscv64/expansions.rs"
            stale.write_bytes(stale.read_bytes() + b"\n")
            result = self.run_generator(root, "--check")
            self.assertEqual(result.returncode, 2)
            self.assertIn(str(stale), result.stderr)
            result = self.run_generator(root, "--target-dir", root / "targets/aarch64", "--check")
            self.assertEqual(result.returncode, 0, result.stderr)

    def test_a_single_file_option_selects_the_aarch64_target(self):
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "regfile.rs"
            result = self.run_generator(ROOT, "--output", output, "--check")
            self.assertEqual(result.returncode, 2)
            result = self.run_generator(ROOT, "--output", output)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(output.read_bytes(),
                             (ROOT / "crates/evocc-mir/src/isa/aarch64/regfile.rs").read_bytes())


if __name__ == "__main__":
    unittest.main()
