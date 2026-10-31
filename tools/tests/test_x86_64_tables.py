from __future__ import annotations

import hashlib
import importlib.util
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TABLES = ROOT / 'targets/x86_64'
spec = importlib.util.spec_from_file_location('x86_target_generator', ROOT / 'tools/generate-target.py')
gen = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = gen
spec.loader.exec_module(gen)


def rebound(source: bytes, old: bytes, new: bytes) -> bytes:
    assert source.count(old) == 1
    lines = source.replace(old, new).splitlines(keepends=True)
    digest = hashlib.sha256(b''.join(line for line in lines if not line.startswith(b'sha256 '))).hexdigest()
    return b''.join(b'sha256 ' + digest.encode() + b'\n' if line.startswith(b'sha256 ') else line for line in lines)


class X86TableTests(unittest.TestCase):
    def description(self):
        description = gen.parse_description((TABLES / 'regfile').read_bytes(), 'x86_64')
        gen.validate(description)
        return description

    def test_register_names_and_reserved_roles(self):
        description = self.description()
        self.assertEqual(description.views['gpr64'].names,
                         ('rax', 'rcx', 'rdx', 'rbx', 'rsp', 'rbp', 'rsi', 'rdi',
                          'r8', 'r9', 'r10', 'r11', 'r12', 'r13', 'r14', 'r15'))
        self.assertEqual(description.views['gpr8'].names[4:8], ('spl', 'bpl', 'sil', 'dil'))
        self.assertEqual(description.roles['SCRATCH'].number, 11)
        self.assertEqual(description.roles['SCRATCH_UNIT'].number, 10)
        self.assertIsNone(description.roles['LINK_REGISTER'])
        self.assertIsNone(description.roles['PLATFORM_REGISTER'])
        generated = gen.render_mir(description)
        self.assertIn('SCRATCH_GPR64: &str = "r11"', generated)
        self.assertNotIn('RegisterBank, RegisterView', generated)
        self.assertEqual(generated.encode(), (ROOT / 'crates/evocc-mir/src/isa/x86_64/regfile.rs').read_bytes())

    def test_sysv_register_order_and_va_list_offsets(self):
        description = self.description()
        abi = gen.parse_abi((TABLES / 'abi-linux').read_bytes(), 'x86_64')
        values = gen.abi_values(abi, description)
        self.assertEqual(values['argument_banks'], [(7, 6, 2, 1, 8, 9), tuple(range(64, 72))])
        self.assertEqual(values['result_banks'], [(0, 2), (64, 65)])
        self.assertEqual(values['va_list'], [0, 4, 8, 16])
        self.assertEqual(values['trap_status'], 132)
        self.assertEqual(values['va_list_bytes'], 24)
        self.assertEqual(values['variadic_vector_count'], 0)
        self.assertEqual(values['variadic_save_bytes'], [8, 16])
        self.assertEqual(values['partially_preserved'], ())
        self.assertIsNone(values['result_overflow'])
        generated = gen.render_abi(description, [abi], [])
        self.assertIn('pub const LINUX: X86_64Abi', generated)
        self.assertEqual(generated.encode(), (ROOT / 'crates/evocc-mir/src/isa/x86_64/abi_tables.rs').read_bytes())

    def test_missing_named_view_cannot_drop_prefix_requirements(self):
        source = (TABLES / 'regfile').read_bytes()
        row = next(line + b'\n' for line in source.splitlines() if line.startswith(b'view-names gpr64 '))
        source = rebound(source, row, b'view gpr64 gpr 64 r\n')
        with self.assertRaisesRegex(gen.TargetDescriptionError, 'prefix family'):
            gen.validate(gen.parse_description(source, 'x86_64'))

    def test_abi_rejects_foreign_va_list_layout_and_reserved_arguments(self):
        source = (TABLES / 'abi-linux').read_bytes()
        for old, new, reason in [
            (b'va-list general-offset 0\n', b'va-list stack 0\n', 'va-list'),
            (b'arguments gpr list 7 6 2 1 8 9\n', b'arguments gpr list 7 6 2 1 8 10\n', 'reserved'),
        ]:
            with self.subTest(reason=reason), self.assertRaisesRegex(gen.TargetDescriptionError, reason):
                gen.validate_abi(gen.parse_abi(rebound(source, old, new), 'x86_64'), self.description())

    def test_expansion_table_rejects_reserved_duplicate_and_missing_facts(self):
        source = (TABLES / 'expansions').read_bytes()
        for old, new, reason in [
            (b'clobbers division 0 2\n', b'clobbers division 0 10\n', 'unreserved'),
            (b'clobbers division 0 2\n', b'clobbers division 0 0\n', 'duplicate'),
            (b'clobbers division 0 2\n', b'', 'missing'),
            (b'string-copy-min-bytes 65\n', b'string-copy-min-bytes 0\n', 'positive'),
        ]:
            with self.subTest(reason=reason), self.assertRaisesRegex(gen.TargetDescriptionError, reason):
                gen.x86_tables().parse_expansions(rebound(source, old, new), self.description())

    def test_expansion_output_matches_the_description(self):
        tables = gen.x86_tables()
        parsed = tables.parse_expansions((TABLES / 'expansions').read_bytes(), self.description())
        self.assertEqual(parsed[1]['division'], (0, 2))
        self.assertEqual(parsed[1]['string_copy'], (1, 6, 7))
        self.assertEqual(parsed[2], 65)
        self.assertEqual(tables.render_expansions(parsed).encode(),
                         (ROOT / 'crates/evocc-mir/src/isa/x86_64/expansions.rs').read_bytes())

    def test_encodings_reject_bad_fields_and_keep_generated_output(self):
        source = (TABLES / 'encodings').read_bytes()
        tables = gen.x86_tables()
        self.assertEqual(tables.render_encodings(tables.parse_encodings(source)).encode(),
                         (ROOT / 'crates/evocc-mir/src/isa/x86_64/encodings.rs').read_bytes())
        for old, new in [
            (b'field immediate signed 32\n', b'field immediate unsigned 32\n'),
            (b'field displacement signed 32\n', b'field displacement signed 64\n'),
            (b'nop-bytes 1\n', b'nop-bytes 0\n'),
        ]:
            with self.subTest(new=new), self.assertRaises(gen.TargetDescriptionError):
                tables.parse_encodings(rebound(source, old, new))

    def test_varargs_storage_and_count_do_not_overlap_the_argument_contract(self):
        source = (TABLES / 'abi-linux').read_bytes()
        for old, new, reason in [
            (b'va-list-bytes 24\n', b'va-list-bytes 16\n', 'storage'),
            (b'variadic-vector-count gpr 0\n', b'variadic-vector-count gpr 7\n', 'argument'),
            (b'indirect-result gpr 7\n', b'indirect-result gpr 0\n', 'first general'),
            (b'arguments gpr list 7 6 2 1 8 9\n', b'arguments gpr list\n', 'first general'),
        ]:
            with self.subTest(reason=reason), self.assertRaisesRegex(gen.TargetDescriptionError, reason):
                gen.validate_abi(gen.parse_abi(rebound(source, old, new), 'x86_64'), self.description())


if __name__ == '__main__':
    unittest.main()
