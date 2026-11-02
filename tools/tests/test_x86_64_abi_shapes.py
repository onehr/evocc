from __future__ import annotations

import importlib.util
import re
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location('x86_abi_shapes', ROOT / 'tools/x86_64/abi_shapes.py')
shapes = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = shapes
spec.loader.exec_module(shapes)


class AbiShapeTests(unittest.TestCase):
    def setUp(self):
        self.files = shapes.sources()

    def test_every_record_crosses_in_both_directions_at_each_position(self):
        subject, driver = self.files['subject.c'], self.files['driver.c']
        for name in shapes.RECORDS:
            self.assertIn(f'ev_through_{name}(void)', subject)
            self.assertIn(f'drv_through_{name}(void)', driver)
            self.assertIn(f'ref_pass5_{name}(', subject)
            self.assertIn(f'ev_stack_{name}(', driver)
            self.assertIn(f'ev_make_{name}(void)', driver)

    def test_the_registers_run_out_inside_the_list_of_records(self):
        self.assertIn('ev_many(', self.files['subject.c'])
        self.assertIn('drv_through_many(void)', self.files['driver.c'])

    def test_a_memory_result_returns_its_address(self):
        driver = self.files['driver.c']
        for name in shapes.SRET_CHECKED:
            self.assertIn(f'sret_rax_{name}', driver)
        self.assertIn('call ev_make_m24@PLT', driver)

    def test_wide_integers_start_at_every_register_position(self):
        subject = self.files['subject.c']
        positions = {int(m) for m in re.findall(r'ev_pair(\d+)\(', subject)}
        self.assertEqual(positions, set(range(8)))

    def test_the_driver_counts_its_checks(self):
        driver = self.files['driver.c']
        counted = int(re.search(r'printf\("checks=(\d+) failed', driver).group(1))
        self.assertEqual(counted, driver.count('puts("FAIL'))


def fresh_shapes():
    """A new copy of the generator: `--sse` and `--x87` change its tables."""
    module_spec = importlib.util.spec_from_file_location('x86_abi_shapes_x87', ROOT / 'tools/x86_64/abi_shapes.py')
    module = importlib.util.module_from_spec(module_spec)
    sys.modules[module_spec.name] = module
    module_spec.loader.exec_module(module)
    return module


class X87ShapeTests(unittest.TestCase):
    def setUp(self):
        self.shapes = fresh_shapes()
        self.files = self.shapes.sources(x87=True)

    def test_the_shapes_of_long_double_and_complex_cross_in_both_directions(self):
        subject, driver = self.files['subject.c'], self.files['driver.c']
        for name in self.shapes.X87_RECORDS:
            self.assertIn(f'ev_through_{name}(void)', subject)
            self.assertIn(f'drv_through_{name}(void)', driver)
            self.assertIn(f'ev_stack_{name}(', driver)
        for name, _, _ in self.shapes.X87_SCALARS:
            self.assertIn(f'ev_{name}(', subject)

    def test_the_options_imply_the_sse_shapes_and_leave_the_integer_ones(self):
        for name in ('sd1', 'sf2', 'm24', 'r16'):
            self.assertIn(name, self.shapes.RECORDS)
        self.assertIn('ev_many_x87(', self.files['subject.c'])
        self.assertIn('drv_through_many_x87(void)', self.files['driver.c'])

    def test_a_memory_result_of_the_new_classes_returns_its_address(self):
        driver = self.files['driver.c']
        for name in ('xld2', 'xsb', 'xpk', 'xcl'):
            self.assertIn(f'sret_rax_{name}', driver)

    def test_the_driver_counts_its_checks(self):
        driver = self.files['driver.c']
        counted = int(re.search(r'printf\("checks=(\d+) failed', driver).group(1))
        self.assertEqual(counted, driver.count('puts("FAIL'))


if __name__ == '__main__':
    unittest.main()
