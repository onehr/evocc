import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "tools/export-sysroot.sh"
ARM = "aarch64-unknown-linux-gnu"
X86 = "x86_64-unknown-linux-gnu"


class TargetHeaderExportTests(unittest.TestCase):
    def test_help_selects_the_target_image(self):
        for target, image in ((ARM, "evo-nexlab:sealed-20260810"),
                              (X86, "evo-nexlab-amd64:sealed")):
            with self.subTest(target=target):
                result = subprocess.run(["sh", str(SCRIPT), "--target", target, "--help"],
                                        capture_output=True, text=True)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn(image, result.stdout)
                self.assertIn("licenses/" + target, result.stdout)

    def test_unknown_target_does_not_create_a_destination(self):
        with tempfile.TemporaryDirectory() as directory:
            destination = Path(directory) / "headers"
            result = subprocess.run(["sh", str(SCRIPT), "--target=i686-unknown-linux-gnu",
                                     str(destination)], capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("unsupported target", result.stderr)
            self.assertFalse(destination.exists())

    def test_host_and_container_use_the_same_target(self):
        arm = json.loads((ROOT / "contracts" / f"sysroot-{ARM}.json").read_text())
        cases = (([], ARM, "linux/arm64", arm["image"], arm["image_digest"]),
                 (["--target", X86], X86, "linux/amd64", "evo-nexlab-amd64:sealed", "sha256:" + "1" * 64),
                 (["--target=" + X86], X86, "linux/amd64", "evo-nexlab-amd64:sealed", "sha256:" + "1" * 64))
        for options, target, platform, image, digest in cases:
            with self.subTest(options=options), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                (root / "tools").mkdir()
                (root / "contracts").mkdir()
                script = root / "tools/export-sysroot.sh"
                shutil.copyfile(SCRIPT, script)
                (root / "contracts/build-environment.json").write_text(json.dumps({
                    "buildImageX86_64": {"sealedImageTag": image, "sealedImageId": digest}}))
                metadata = [{"Id": digest, "configuration": {"descriptor": {"digest": digest}}}]
                runtime = root / ("container" if sys.platform == "darwin" else "docker")
                runtime.write_text(
                    f"#!{sys.executable}\nimport json, sys\nfrom pathlib import Path\n"
                    f"with Path({str(root / 'calls')!r}).open('a') as out:\n"
                    "    out.write(json.dumps(sys.argv[1:]) + '\\n')\n"
                    f"print(json.dumps({metadata!r} if sys.argv[1] == 'image' else "
                    "{'files': {}, 'licenses': {}}))\n")
                runtime.chmod(0o755)
                env = dict(os.environ, PATH=str(root) + os.pathsep + os.environ["PATH"])
                env.pop("EVOCC_SYSROOT_IMAGE", None)
                result = subprocess.run(["sh", str(script), *options, str(root / "headers")],
                                        env=env, capture_output=True, text=True)
                self.assertEqual(result.returncode, 0, result.stderr)
                calls = [json.loads(line) for line in (root / "calls").read_text().splitlines()]
                run, = [argv for argv in calls if argv[0] == "run"]
                self.assertEqual(run[run.index("--platform") + 1], platform)
                self.assertEqual(run[run.index("--target") + 1], target)
                self.assertEqual(run[run.index("--network") + 1], "none")
                self.assertIn(image if sys.platform == "darwin" else digest, run)
                self.assertTrue((root / "contracts" / f"sysroot-{target}.json").is_file())

    def test_x86_header_contract_matches_the_build_image(self):
        build = json.loads((ROOT / "contracts/build-environment.json").read_text())["buildImageX86_64"]
        snapshot = build["aptSnapshot"]
        packages = snapshot["packageManifest"]
        self.assertEqual(packages, sorted(set(packages)))
        self.assertEqual(len(packages), snapshot["packageCount"])
        self.assertEqual(hashlib.sha256(("\n".join(packages) + "\n").encode()).hexdigest(),
                         snapshot["packageManifestSha256"])
        contract = json.loads((ROOT / "contracts" / f"sysroot-{X86}.json").read_text())
        self.assertEqual(contract["target"], X86)
        self.assertEqual(contract["image"], build["sealedImageTag"])
        self.assertEqual(contract["image_digest"], build["sealedImageId"])
        self.assertIn("14.2.0", contract["gcc_version"])
        files = contract["files"]
        self.assertIn("usr/include/x86_64-linux-gnu/asm/unistd.h", files)
        self.assertIn("usr/lib/gcc/x86_64-linux-gnu/14/include/stddef.h", files)
        self.assertEqual(len(files), len({path.lower() for path in files}))
        excluded = contract["excluded_case_collisions"]
        self.assertEqual(excluded, sorted(set(excluded)))
        self.assertTrue(all(path not in files for path in excluded))
        self.assertFalse(any(path.startswith("usr/include/aarch64-linux-gnu/") for path in files))
        root = ROOT / "sysroot" / X86
        if root.is_dir():
            actual = {p.relative_to(root).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
                      for p in root.rglob("*") if p.is_file()}
            self.assertEqual(actual, files)
            licenses = root.parent / "licenses" / X86
            actual_licenses = {p.relative_to(licenses).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
                               for p in licenses.rglob("*") if p.is_file()}
            self.assertEqual(actual_licenses, contract["licenses"])


if __name__ == "__main__":
    unittest.main()
