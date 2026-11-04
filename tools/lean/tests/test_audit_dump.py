"""The Lean dump prints each pinned definition whole, so that a change to any part of it changes its
digest. The probe declares small definitions, dumps them in two variants with the real template of
`audit_dump.py`, and compares the text that the receipt digests."""
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import audit
import audit_dump

LEAN = Path(__file__).resolve().parents[3] / "lean"

# The template reads the registries of EvoIR, which the probe does not import.
STUBS = """\
namespace EvoIR
structure ProbeRule where
  render : String
def registry : List ProbeRule := []
namespace Guards
def registry : List ProbeRule := []
end Guards
end EvoIR
"""

# Each definition differs between the two variants in one place that the default printer hides, and
# `same` does not differ.
PROBE = """\
namespace Probe
def deep (x : Nat) : Nat :=
  {nest}
def count : Nat → Nat
  | 0 => 1
  | n + 1 => {factor} * count n
def fin (n : Nat) (h : n < 4) : Fin 5 := ⟨n, Nat.lt_of_lt_of_le h (by decide)⟩
structure Word where
  v : Nat
{instances}
def sum (a b : Word) : Word := a + b
def same (x : Nat) : Nat := x + 1
end Probe
"""
INSTANCES = {
    "first": "instance first : Add Word := ⟨fun a b => ⟨a.v + b.v⟩⟩",
    "second": "instance second : Add Word := ⟨fun a b => ⟨a.v * b.v⟩⟩",
}
NAMES = ["Probe.deep", "Probe.count", "Probe.fin", "Probe.sum", "Probe.same"]


def dump(leaf, factor, instances):
    """The `definitions` of the dump of the probe, by name."""
    levels = 60
    nest = "(x + " * levels + leaf + ")" * levels
    probe = PROBE.format(
        nest=nest, factor=factor, instances="\n".join(INSTANCES[name] for name in instances))
    template = audit_dump.DUMP_TEMPLATE % {
        "targets": "", "definitions": audit.lean_name_list(NAMES)}
    assert "import EvoIR\n" in template
    source = template.replace("import EvoIR\n", STUBS + probe, 1)
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "Probe.lean"
        path.write_text(source, encoding="utf-8")
        # The directory of the toolchain file selects the toolchain, as for the gate.
        done = subprocess.run(["lean", str(path)], cwd=LEAN, capture_output=True, text=True)
    assert done.returncode == 0, done.stdout + done.stderr
    marker = "===AUDIT-JSON==="
    assert marker in done.stdout, done.stdout
    entries = json.loads(done.stdout.split(marker, 1)[1])["definitions"]
    return {entry["name"]: entry for entry in entries}


class DumpIsWholeTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.one = dump("0", "2", ["first", "second"])
        cls.two = dump("1", "3", ["second", "first"])

    def text(self, variant, name):
        return audit.definition_text(variant[name])

    def changed(self, name):
        return self.text(self.one, name) != self.text(self.two, name)

    def test_a_change_below_the_depth_limit_of_the_printer_changes_the_text(self):
        self.assertTrue(self.changed("Probe.deep"))

    def test_a_change_in_the_body_of_a_recursion_changes_the_text(self):
        self.assertTrue(self.changed("Probe.count"))

    def test_a_change_of_the_instance_behind_a_notation_changes_the_text(self):
        self.assertTrue(self.changed("Probe.sum"))

    def test_a_definition_that_does_not_change_keeps_its_text(self):
        self.assertFalse(self.changed("Probe.same"))

    def test_no_term_is_elided(self):
        for variant in (self.one, self.two):
            for name in NAMES:
                self.assertNotIn("⋯", self.text(variant, name), name)


if __name__ == "__main__":
    unittest.main()
