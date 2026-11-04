"""The header export preserves files and records their actual byte hashes."""

import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tarfile
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "tools/export-sysroot.sh"
CONTRACT = ROOT / "contracts/sysroot-aarch64-unknown-linux-gnu.json"


def check_files(root, contract):
    # An export made before a directory was excluded still holds it. Those
    # files never ship, so the check ignores them.
    excluded = tuple(path + "/" for path in contract.get("excluded_directories", []))
    actual = {p.relative_to(root).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
              for p in root.rglob("*") if p.is_file()}
    actual = {path: digest for path, digest in actual.items() if not path.startswith(excluded)}
    if actual != contract["files"]:
        raise AssertionError("the sysroot files differ from the contract; "
                             "export again into an empty directory")
    if len(actual) != len({path.lower() for path in actual}):
        raise AssertionError("the sysroot contains case-colliding paths")


class HeaderExportTests(unittest.TestCase):
    def test_release_workflow_exports_headers_and_runs_the_cross_object(self):
        workflow = (ROOT / ".github/workflows/release.yml").read_text()
        for command in ("tools/export-sysroot.sh", "linux-headers.tar.gz",
                        "cross-hello.o", 'test "$(./cross-hello)"'):
            self.assertIn(command, workflow)

    def test_script_exists_and_documents_its_destination(self):
        result = subprocess.run(["sh", str(SCRIPT), "--help"], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("DESTINATION", result.stdout)
        self.assertIn("evo-nexlab:sealed", result.stdout)

    def test_missing_header_and_changed_bytes_fail_the_contract(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            header = root / "header.h"
            header.write_bytes(b"original")
            contract = {"files": {"header.h": hashlib.sha256(b"original").hexdigest()}}
            check_files(root, contract)
            header.write_bytes(b"changed")
            with self.assertRaises(AssertionError):
                check_files(root, contract)
            header.unlink()
            with self.assertRaises(AssertionError):
                check_files(root, contract)

    def test_excluded_collisions_are_sorted_and_not_shipped(self):
        contract = json.loads(CONTRACT.read_text())
        excluded = contract["excluded_case_collisions"]
        self.assertEqual(excluded, sorted(set(excluded)))
        for path in excluded:
            self.assertNotEqual(Path(path).name, Path(path).name.lower())
            self.assertNotIn(path, contract["files"])

    def test_excluded_directories_are_not_shipped(self):
        contract = json.loads(CONTRACT.read_text())
        excluded = contract["excluded_directories"]
        self.assertEqual(excluded, sorted(set(excluded)))
        for directory in ("usr/include/c++", "usr/include/clang",
                          "usr/include/aarch64-linux-gnu/c++", "usr/include/x86_64-linux-gnu"):
            self.assertIn(directory, excluded)
        for path in contract["files"]:
            self.assertFalse(path.startswith(tuple(d + "/" for d in excluded)), path)
        # The C search path of the driver stays: the multiarch and GCC directories.
        self.assertIn("usr/include/aarch64-linux-gnu/asm/unistd.h", contract["files"])
        self.assertIn("usr/lib/gcc/aarch64-linux-gnu/14/include/stddef.h", contract["files"])

    def test_an_older_export_may_hold_excluded_directories_only(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "usr/include").mkdir(parents=True)
            (root / "usr/include/stdio.h").write_bytes(b"stdio")
            contract = {"excluded_directories": ["usr/include/c++"],
                        "files": {"usr/include/stdio.h": hashlib.sha256(b"stdio").hexdigest()}}
            (root / "usr/include/c++/14").mkdir(parents=True)
            (root / "usr/include/c++/14/vector").write_bytes(b"vector")
            check_files(root, contract)
            (root / "usr/include/extra.h").write_bytes(b"extra")
            with self.assertRaises(AssertionError):
                check_files(root, contract)

    def test_default_image_is_the_contract_image(self):
        contract = json.loads(CONTRACT.read_text())
        script = SCRIPT.read_text()
        image = re.search(r'^pinned_image = "([^"]+)"$', script, re.M)
        digest = re.search(r'^pinned_digest = "([^"]+)"$', script, re.M)
        self.assertEqual(image and image[1], contract["image"])
        self.assertEqual(digest and digest[1], contract["image_digest"])

    def test_real_export_matches_the_tracked_contract_when_present(self):
        root = Path(os.environ.get("EVOCC_SYSROOT", ROOT / "sysroot/aarch64-unknown-linux-gnu"))
        if not root.exists():
            self.skipTest("the exported sysroot is absent")
        contract = json.loads(CONTRACT.read_text())
        self.assertEqual(contract["target"], "aarch64-unknown-linux-gnu")
        self.assertRegex(contract["image_digest"], r"^sha256:[0-9a-f]{64}$")
        self.assertIn("14.2.0", contract["gcc_version"])
        self.assertIn("usr/include/stdio.h", contract["files"])
        check_files(root, contract)

    def test_release_archive_carries_complete_headers_beside_bin(self):
        archive = os.environ.get("EVOCC_RELEASE_ARCHIVE")
        if not archive:
            self.skipTest("no release archive was supplied")
        contract = json.loads(CONTRACT.read_text())
        with tarfile.open(archive) as package:
            files = {member.name: member for member in package.getmembers() if member.isfile()}
            sums = [name for name in files if name.endswith("/SHA256SUMS")]
            self.assertEqual(len(sums), 1)
            prefix = sums[0].removesuffix("SHA256SUMS")
            for binary in ("evo", "evocc", "evocc-checker", "evoir-sem"):
                self.assertIn(prefix + "bin/" + binary, files)
            for text in ("musl/COPYRIGHT", "libuv/LICENSE", "gmp/lgpl-3.0.txt", "gmp/gpl-3.0.txt"):
                self.assertIn(prefix + "licenses/runtime/" + text, files)
            listed = {}
            for line in package.extractfile(files[sums[0]]).read().decode().splitlines():
                digest, name = line.split("  ", 1)
                data = package.extractfile(files[prefix + name]).read()
                self.assertEqual(hashlib.sha256(data).hexdigest(), digest, name)
                listed[name] = digest
            self.assertEqual(set(files), {prefix + name for name in listed} | {sums[0]})
            header_prefix = "sysroot/aarch64-unknown-linux-gnu/"
            headers = {name.removeprefix(header_prefix): digest for name, digest in listed.items()
                       if name.startswith(header_prefix)}
            self.assertEqual(headers, contract["files"])
            self.assertEqual(len(headers), len({path.lower() for path in headers}))


RISCV64 = "riscv64-unknown-linux-gnu"
RISCV64_CONTRACT = ROOT / f"contracts/sysroot-{RISCV64}.json"


class Riscv64HeaderExportTests(unittest.TestCase):
    def test_help_names_the_target_and_both_images(self):
        result = subprocess.run(["sh", str(SCRIPT), "--target", RISCV64, "--help"],
                                capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("evo-riscv64-probe:20261028", result.stdout)
        self.assertIn("evo-nexlab:sealed", result.stdout)
        self.assertIn(f"licenses/{RISCV64}/", result.stdout)

    def test_an_unknown_target_is_refused(self):
        result = subprocess.run(["sh", str(SCRIPT), "--target=sparc", "--help"],
                                capture_output=True, text=True)
        self.assertEqual(result.returncode, 1)
        self.assertIn("unknown target sparc", result.stderr)

    def test_the_script_the_contract_and_the_environment_name_one_image(self):
        contract = json.loads(RISCV64_CONTRACT.read_text())
        environment = json.loads((ROOT / "contracts/build-environment.json").read_text())
        probe = environment["riscv64ProbeImage"]
        script = SCRIPT.read_text()
        image = re.search(r'^riscv64_image = "([^"]+)"$', script, re.M)
        digest = re.search(r'^riscv64_digest = "([^"]+)"$', script, re.M)
        self.assertEqual(image and image[1], contract["image"])
        self.assertEqual(digest and digest[1], contract["image_digest"])
        self.assertEqual(probe["reference"], contract["image"])
        self.assertEqual(probe["indexDigest"], contract["image_digest"])
        self.assertEqual(probe["sysrootContract"], f"contracts/sysroot-{RISCV64}.json")
        dockerfile = ROOT / probe["dockerfile"]
        self.assertEqual(hashlib.sha256(dockerfile.read_bytes()).hexdigest(),
                         probe["dockerfileSha256"])

    def test_the_cross_packages_are_placed_where_the_driver_searches(self):
        contract = json.loads(RISCV64_CONTRACT.read_text())
        self.assertEqual(contract["target"], RISCV64)
        self.assertEqual(contract["placed"], {
            "/usr/riscv64-linux-gnu/include": "usr/include",
            "/usr/lib/gcc-cross/riscv64-linux-gnu/14/include":
                "usr/lib/gcc/riscv64-linux-gnu/14/include"})
        for path in ("usr/include/stdio.h", "usr/include/linux/types.h",
                     "usr/include/gnu/stubs-lp64d.h",
                     "usr/lib/gcc/riscv64-linux-gnu/14/include/stddef.h"):
            self.assertIn(path, contract["files"])
        for path in contract["files"]:
            self.assertNotIn("riscv64-linux-gnu/include", path)
            self.assertNotIn("gcc-cross", path)
        self.assertEqual(sorted(contract["packages"]), [
            "libc6-dev-riscv64-cross", "libgcc-14-dev-riscv64-cross",
            "linux-libc-dev-riscv64-cross"])

    def test_excluded_collisions_are_not_shipped(self):
        contract = json.loads(RISCV64_CONTRACT.read_text())
        excluded = contract["excluded_case_collisions"]
        self.assertEqual(excluded, sorted(set(excluded)))
        for path in excluded:
            self.assertNotIn(path, contract["files"])
        self.assertEqual(len(contract["files"]),
                         len({path.lower() for path in contract["files"]}))

    def test_real_export_matches_the_tracked_contract_when_present(self):
        root = ROOT / "sysroot" / RISCV64
        if not root.exists():
            self.skipTest("the exported RISC-V64 sysroot is absent")
        check_files(root, json.loads(RISCV64_CONTRACT.read_text()))


class ReleaseArchiveTargetsTests(unittest.TestCase):
    def test_release_archive_carries_the_headers_of_every_linux_target(self):
        archive = os.environ.get("EVOCC_RELEASE_ARCHIVE")
        if not archive:
            self.skipTest("no release archive was supplied")
        with tarfile.open(archive) as package:
            files = {member.name.split("/", 1)[1]: package.extractfile(member).read()
                     for member in package.getmembers() if member.isfile()}
        for target in ("aarch64-unknown-linux-gnu", "x86_64-unknown-linux-gnu", RISCV64):
            path = ROOT / f"contracts/sysroot-{target}.json"
            contract = json.loads(path.read_text())
            for tree, pinned in ((f"sysroot/{target}/", contract["files"]),
                                 (f"sysroot/licenses/{target}/", contract["licenses"])):
                with self.subTest(tree=tree):
                    held = {name.removeprefix(tree): hashlib.sha256(data).hexdigest()
                            for name, data in files.items() if name.startswith(tree)}
                    self.assertEqual(held, pinned)
            self.assertEqual(files[f"sysroot/{target}.json"], path.read_bytes())


if __name__ == "__main__":
    unittest.main()
