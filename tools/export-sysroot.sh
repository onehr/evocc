#!/bin/sh
# Export only the C header directories of the pinned sealed image, and the
# license texts of the Debian packages that own those headers.
# Usage: tools/export-sysroot.sh [--target TRIPLE] [DESTINATION]
# TRIPLE is aarch64-unknown-linux-gnu (the default), riscv64-unknown-linux-gnu
# or x86_64-unknown-linux-gnu.
# The default DESTINATION is sysroot/TRIPLE, on any host volume. The license
# texts go to licenses/TRIPLE/ beside DESTINATION, outside the header tree.
# The default image of AArch64 is evo-nexlab:sealed-20260810, that of RISC-V64
# is evo-riscv64-probe:20261028 and that of x86-64 is evo-nexlab-amd64:sealed,
# the images of the contracts. The digest must be the pinned digest.
# EVOCC_SYSROOT_IMAGE names another image, and its export changes the contract.
# The export leaves out the directories that a C compiler for the target does
# not read: the C++ headers, the Clang headers and the multiarch directories
# of other architectures. The contract lists them.
# The RISC-V64 cross packages install their headers below
# /usr/riscv64-linux-gnu/include and their GCC headers below
# /usr/lib/gcc-cross. The export places them at usr/include and
# usr/lib/gcc, where the driver searches a Linux sysroot.
set -eu
exec python3 - "$0" "$@" <<'PY'
import argparse, hashlib, json, os, re, shutil, subprocess, sys, tempfile
from pathlib import Path

script = Path(sys.argv[1]).resolve()
repo = script.parent.parent
parser = argparse.ArgumentParser(add_help=False)
parser.add_argument("--target", default="aarch64-unknown-linux-gnu")
parser.add_argument("--inside", nargs=4)
parser.add_argument("--help", "-h", action="store_true")
parser.add_argument("destination", nargs="?")
options = parser.parse_args(sys.argv[2:])
target = options.target
# The image of contracts/sysroot-aarch64-unknown-linux-gnu.json. Apple container
# cannot run a local image by its digest, so the export checks the digest.
pinned_image = "evo-nexlab:sealed-20260810"
pinned_digest = "sha256:2c23684c9cc5ef5899073b59844fa47cc3c1d894f2316e21f25d5d85be5a10e2"
# The image of contracts/sysroot-riscv64-unknown-linux-gnu.json, which
# docs/design/riscv64-linux.md Section 5.2 pins by its index digest.
riscv64_image = "evo-riscv64-probe:20261028"
riscv64_digest = "sha256:c9e7d70fb97264c21dd1a3b24657d5fceab0aca88e2a59f92fe876d3f8c09a79"

def fail(message):
    raise SystemExit("export-sysroot: " + message)

# Per target: the multiarch name, the container platform and the compiler.
profiles = {
    "aarch64-unknown-linux-gnu": ("aarch64-linux-gnu", "linux/arm64", "gcc"),
    "riscv64-unknown-linux-gnu": ("riscv64-linux-gnu", "linux/arm64", "riscv64-linux-gnu-gcc-14"),
    "x86_64-unknown-linux-gnu": ("x86_64-linux-gnu", "linux/amd64", "gcc"),
}
if target not in profiles:
    fail("unsupported target: unknown target " + target + "; use " + " or ".join(profiles))
multiarch, platform, compiler = profiles[target]

def pin(name):
    # The image and the digest that the export of a target pins. The image of
    # x86-64 is the one of contracts/build-environment.json.
    if name == "riscv64-unknown-linux-gnu":
        return riscv64_image, riscv64_digest
    if name == "x86_64-unknown-linux-gnu":
        build = json.loads((repo / "contracts/build-environment.json").read_text())["buildImageX86_64"]
        return build["sealedImageTag"], build["sealedImageId"]
    return pinned_image, pinned_digest

def query(*argv):
    return subprocess.check_output(argv, text=True).strip()

def keep(output, data):
    # Write a new file. An existing file must already hold the same bytes.
    output.parent.mkdir(parents=True, exist_ok=True)
    if not output.exists():
        output.write_bytes(data)
    elif not output.is_file() or output.read_bytes() != data:
        fail("existing file differs; keep it intact: " + str(output))

def place(path):
    # The place in the sysroot of a path below / in the image. The RISC-V64
    # cross packages install below /usr/riscv64-linux-gnu and /usr/lib/gcc-cross.
    for installed, placed in (("usr/riscv64-linux-gnu/", "usr/"),
                              ("usr/lib/gcc-cross/", "usr/lib/gcc/")):
        if target == "riscv64-unknown-linux-gnu" and path.startswith(installed):
            return placed + path[len(installed):]
    return path

def unread(path):
    # A directory that C code for the target does not include from: C++,
    # Clang, or the multiarch directory of another architecture.
    parts = path.split("/")
    if parts[:2] != ["usr", "include"] or len(parts) not in (3, 4):
        return False
    if len(parts) == 4:
        return parts[2] == multiarch and parts[3] == "c++"
    return parts[2] in ("c++", "clang") or (
        parts[2] != multiarch and re.fullmatch(r"[a-z0-9_]+-linux-gnu[a-z0-9]*", parts[2]) is not None)

if options.inside:
    destination, licenses = map(Path, options.inside[:2])
    digest, image = options.inside[2:]
    # Copy inside Linux first; a host volume can merge case-distinct names.
    staged = tempfile.TemporaryDirectory(prefix="evocc-sysroot-")
    staging = Path(staged.name)
    if query(compiler, "-dumpmachine") != multiarch:
        fail("the image does not contain " + compiler + " for " + multiarch)
    includes = [Path("/usr/riscv64-linux-gnu/include" if target == "riscv64-unknown-linux-gnu"
                     else "/usr/include")]
    absent = []
    for name in ("include", "include-fixed"):
        path = Path(query(compiler, "-print-file-name=" + name))
        if path.is_absolute() and path.is_dir():
            includes.append(path)
        elif name == "include-fixed":
            absent.append(name)
        else:
            fail("GCC resource headers are absent")
    files, skipped, origins = {}, set(), {}
    total = 0
    for directory in includes:
        for base, subdirectories, names in os.walk(directory, followlinks=True):
            for name in sorted(subdirectories):
                path = place((Path(base) / name).relative_to("/").as_posix())
                if unread(path):
                    subdirectories.remove(name)
                    skipped.add(path)
            for name in sorted(names):
                source = Path(base) / name
                if not source.is_file():
                    fail("not a readable header file: " + str(source))
                relative = Path(place(source.relative_to("/").as_posix()))
                data = source.read_bytes()
                total += len(data)
                if total > 500 * 1024 * 1024:
                    fail("header export exceeds 500 MiB")
                keep(staging / relative, data)
                files[relative.as_posix()] = hashlib.sha256(data).hexdigest()
                origins[relative.as_posix()] = source
    groups = {}
    for path in files:
        groups.setdefault(path.lower(), []).append(path)
    excluded = sorted(path for group in groups.values() if len(group) > 1
                      for path in group if any(c.isupper() for c in Path(path).name))
    for path in excluded:
        (staging / path).unlink()
        del files[path]
    if len(files) != len({path.lower() for path in files}):
        fail("case collisions remain after excluding uppercase basenames")
    for path in files:
        keep(destination / path, (staging / path).read_bytes())
    staged.cleanup()
    actual = {p.relative_to(destination).as_posix() for p in destination.rglob("*") if p.is_file()}
    if actual != files.keys():
        fail("destination holds files that this export does not select; export into an empty directory")
    # The walk follows directory links. Ask dpkg for the owner of each real path.
    real = {path: os.path.realpath(origins[path]) for path in files}
    names, owners = sorted(set(real.values())), {}
    for start in range(0, len(names), 256):
        found = subprocess.run(["dpkg-query", "-S", *names[start:start + 256]],
                               capture_output=True, text=True).stdout
        for line in found.splitlines():
            owner, _, path = line.partition(": ")
            if not owner.startswith("diversion by "):
                owners[path] = [name.split(":")[0] for name in owner.split(", ")]
    packages = {}
    for path in files:
        if real[path] not in owners:
            fail("no Debian package owns " + path)
        for name in owners[real[path]]:
            packages[name] = packages.get(name, 0) + 1
    versions = dict(line.split("\t") for line in query(
        "dpkg-query", "-W", "-f", "${Package}\t${Version}\n", *packages).splitlines())
    # Each owner's copyright file, and the common license texts that it cites.
    def text(path):
        if not path.is_file():
            fail("the license text is absent: " + str(path))
        return path.read_bytes()
    texts = {name + "/copyright": text(Path("/usr/share/doc", name, "copyright"))
             for name in packages}
    for data in list(texts.values()):
        cited = r"/usr/share/common-licenses/([\w.+-]*\w)"
        for name in re.findall(cited, data.decode("utf-8", "replace")):
            texts["common-licenses/" + name] = text(Path("/usr/share/common-licenses", name))
    for name, data in texts.items():
        keep(licenses / name, data)
    actual = {p.relative_to(licenses).as_posix() for p in licenses.rglob("*") if p.is_file()}
    if actual != texts.keys():
        fail("the license directory contains other files")
    # The AArch64 and x86-64 exports keep the image paths, so their contracts
    # need no map.
    placed = {"placed": {str(p): place(p.relative_to("/").as_posix()) for p in includes}} \
        if target == "riscv64-unknown-linux-gnu" else {}
    print(json.dumps({"target": target, "image": image, "image_digest": digest,
        "gcc_version": query(compiler, "--version").splitlines()[0],
        "directories": [str(p) for p in includes], **placed,
        "excluded_directories": sorted(skipped), "absent": absent,
        "description": "The bundled sysroot does not support these eight netfilter headers. On a case-insensitive volume an include of one of them resolves to the lowercase file of the same name; on a case-sensitive volume it is not found. EvoCC makes no promise about either result. The contract field excluded_case_collisions lists them.",
        "excluded_case_collisions": excluded,
        "packages": {name: {"version": versions[name], "headers": packages[name]}
                     for name in sorted(packages)},
        "licenses": {name: hashlib.sha256(data).hexdigest()
                     for name, data in sorted(texts.items())},
        "files": dict(sorted(files.items()))}, indent=2) + "\n", end="")
    sys.exit(0)

if options.help:
    print("usage: tools/export-sysroot.sh [--target TRIPLE] [DESTINATION]\n"
          "TRIPLE is " + ", ".join(profiles) + ".\n"
          "Export the C headers of the pinned image of TRIPLE, which must have its\n"
          "pinned digest:\n" + "".join(f"  {name}: {pin(name)[0]}, {pin(name)[1]}\n"
                                       for name in profiles) +
          "Leave out the C++ and Clang headers, the headers of other architectures\n"
          "and uppercase case collisions.\n"
          "Export the license texts of their Debian packages to\n"
          "licenses/" + target + "/ beside DESTINATION.\n"
          "EVOCC_SYSROOT_IMAGE names another image; its export changes the contract.")
    sys.exit(0)
pinned_image, pinned_digest = pin(target)
image = os.environ.get("EVOCC_SYSROOT_IMAGE", pinned_image)
destination = Path(options.destination or repo / "sysroot" / target).resolve()
licenses = destination.parent / "licenses" / target
destination.mkdir(parents=True, exist_ok=True)
licenses.mkdir(parents=True, exist_ok=True)
runtime = "container" if sys.platform == "darwin" else "docker"
if not shutil.which(runtime):
    fail("install " + runtime + " and load " + image + " first")
try:
    metadata = json.loads(query(runtime, "image", "inspect", image))[0]
except subprocess.CalledProcessError:
    fail("load " + image + " first, or set EVOCC_SYSROOT_IMAGE to another image")
digest = (metadata["configuration"]["descriptor"]["digest"]
          if runtime == "container" else metadata["Id"])
if image == pinned_image and digest != pinned_digest:
    fail(f"{image} has digest {digest}, not the pinned {pinned_digest}; "
         "load the pinned image, or set EVOCC_SYSROOT_IMAGE to another image")
argv = [runtime, "run", "--rm", "--platform", platform, "--network", "none",
        "--user", f"{os.getuid()}:{os.getgid()}", "-v", f"{script.parent}:/export-tools:ro",
        "-v", f"{destination}:/headers", "-v", f"{licenses}:/licenses"]
if runtime == "docker":
    argv.append("--pull=never")
else:
    argv.extend(["--progress", "none"])
argv.extend([image if runtime == "container" else digest, "sh", "/export-tools/export-sysroot.sh",
             "--target", target, "--inside", "/headers", "/licenses", digest, image])
result = subprocess.run(argv, stdout=subprocess.PIPE, check=True)
if json.loads(query(runtime, "image", "inspect", image))[0] != metadata:
    fail("image metadata changed during export; no contract was written")
contract = json.loads(result.stdout)
path = repo / "contracts" / f"sysroot-{target}.json"
path.parent.mkdir(parents=True, exist_ok=True)
path.write_text(json.dumps(contract, indent=2) + "\n")
print(f"exported {len(contract['files'])} headers to {destination} and "
      f"{len(contract['licenses'])} license texts to {licenses}; contract: {path}")
PY
