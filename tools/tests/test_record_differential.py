"""The records of a seed stay the same without --complex, and --complex adds the three _Complex types."""

from __future__ import annotations

import hashlib
import importlib.util
from pathlib import Path
import unittest

TOOL = Path(__file__).resolve().parents[1] / "record_differential.py"
_spec = importlib.util.spec_from_file_location("record_differential", TOOL)
tool = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(tool)

SEED = 20261104
#: The SHA-256 of the layout source and of the call records of SEED before the option existed.
LAYOUT = "3620edc8401dc5e37efababe7fe7119f9f34b5ef7a920736a39f1626239f03ac"
CALLS = "a2f4a9f6c1b38f0b115fe54ad3b5062f0524c0fa0ebf0d5e06c3bb9b2505139b"


def digest(records) -> str:
    text = "\n".join(f"{r.ni} {r.nf} {r.var} {r.record} {r.sets}" for r in records)
    return hashlib.sha256(text.encode()).hexdigest()


class Seeds(unittest.TestCase):
    def test_the_layout_records_of_an_old_seed_stay_the_same(self) -> None:
        source = tool.layout_source(SEED, 800)
        self.assertEqual(hashlib.sha256(source.encode()).hexdigest(), LAYOUT)
        self.assertNotIn("_Complex", source)

    def test_the_call_records_of_an_old_seed_stay_the_same(self) -> None:
        records = tool.abi_records(SEED, 400, tool.Options())
        self.assertEqual(digest(records), CALLS)
        self.assertFalse(any("_Complex" in r.record for r in records))


class Complex(unittest.TestCase):
    def test_the_layout_gains_members_of_each_complex_type(self) -> None:
        source = tool.layout_source(SEED, 200, True)
        for name in ("float _Complex", "double _Complex", "long double _Complex"):
            with self.subTest(name=name):
                self.assertIn(name, source)
        self.assertNotEqual(source, tool.layout_source(SEED, 200))

    def test_a_call_record_sets_and_checks_each_part_of_a_complex_member(self) -> None:
        records = tool.abi_records(SEED, 100, tool.Options(complex_types=True))
        # A union sets its first member only, so not every record that names a
        # complex member sets it.
        setting = [r for r in records if any(t.endswith("_Complex") for _, _, t in r.sets)]
        self.assertTrue(setting)
        for r in setting:
            self.assertIn("__builtin_complex(", tool.abi_fill(r, "r"))
            self.assertIn("_Complex)(__builtin_complex", tool.abi_check(r, "r", "x"))

    def test_the_other_choices_of_a_record_do_not_change(self) -> None:
        plain = tool.abi_records(SEED, 100, tool.Options())
        extended = tool.abi_records(SEED, 100, tool.Options(complex_types=True))
        for a, b in zip(plain, extended):
            self.assertEqual((a.ni, a.nf, a.var), (b.ni, b.nf, b.var))


if __name__ == "__main__":
    unittest.main()
