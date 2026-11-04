"""The release archive bundles the Linux headers of every Linux target, with licenses and contract."""

import hashlib
import json
from pathlib import Path
import tarfile
import unittest

import test_release_paths as paths


TRIPLES = ("aarch64-unknown-linux-gnu", "x86_64-unknown-linux-gnu", "riscv64-unknown-linux-gnu")
NAME = "evocc-0.1.0-aarch64-apple-darwin"


def add_sysroot(root, triple):
    """Write a small sysroot, its licenses and its contract below `root`."""
    trees = (("files", root / "sysroot" / triple, {"usr/include/stdio.h": b"stdio " + triple.encode()}),
             ("licenses", root / "sysroot/licenses" / triple, {"libc6-dev/copyright": b"license " + triple.encode()}))
    contract = {"target": triple}
    for key, tree, items in trees:
        contract[key] = {}
        for relative, data in items.items():
            (tree / relative).parent.mkdir(parents=True, exist_ok=True)
            (tree / relative).write_bytes(data)
            contract[key][relative] = hashlib.sha256(data).hexdigest()
    (root / "contracts").mkdir(exist_ok=True)
    (root / f"contracts/sysroot-{triple}.json").write_text(json.dumps(contract))


class ReleaseSysrootTests(unittest.TestCase):
    helper = paths.ReleasePathTests("test_clean_binaries_write_the_archive")

    def archive(self, root):
        with tarfile.open(root / f"dist/{NAME}.tar.gz") as package:
            return {member.name: package.extractfile(member).read()
                    for member in package.getmembers() if member.isfile()}

    def test_every_sysroot_comes_with_its_licenses_and_contract(self):
        with self.helper.fixture() as (root, _, env):
            for triple in TRIPLES:
                add_sysroot(root, triple)
            result = self.helper.run_release(root, env)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            files = self.archive(root)
            listed = dict(line.split("  ", 1)[::-1]
                          for line in files[f"{NAME}/SHA256SUMS"].decode().splitlines())
            for triple in TRIPLES:
                contract = (root / f"contracts/sysroot-{triple}.json").read_bytes()
                for name, data in ((f"sysroot/{triple}/usr/include/stdio.h", b"stdio " + triple.encode()),
                                   (f"sysroot/licenses/{triple}/libc6-dev/copyright", b"license " + triple.encode()),
                                   (f"sysroot/{triple}.json", contract)):
                    with self.subTest(name=name):
                        self.assertEqual(files.get(f"{NAME}/{name}"), data)
                        self.assertEqual(listed.get(name), hashlib.sha256(data).hexdigest())

    def test_a_sysroot_that_is_absent_is_not_bundled(self):
        with self.helper.fixture() as (root, _, env):
            add_sysroot(root, TRIPLES[0])
            result = self.helper.run_release(root, env)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            bundled = {name.split("/")[2] for name in self.archive(root) if name.split("/")[1:2] == ["sysroot"]}
            self.assertEqual(bundled, {TRIPLES[0], "licenses", TRIPLES[0] + ".json"})

    def test_headers_or_licenses_that_differ_from_their_contract_refuse_the_archive(self):
        for triple in TRIPLES[1:]:
            for tree in ("sysroot/" + triple + "/usr/include/stdio.h",
                         "sysroot/licenses/" + triple + "/libc6-dev/copyright"):
                with self.subTest(triple=triple, tree=tree), self.helper.fixture() as (root, _, env):
                    for each in TRIPLES:
                        add_sysroot(root, each)
                    (root / tree).write_bytes(b"changed")
                    result = self.helper.run_release(root, env)
                    self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
                    self.assertIn(triple, result.stdout + result.stderr)
                    self.assertIn("differ from their contract", result.stdout + result.stderr)
                    self.assertEqual(list((root / "dist").glob("*.tar.gz")), [])


if __name__ == "__main__":
    unittest.main()
