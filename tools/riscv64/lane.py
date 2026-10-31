#!/usr/bin/env python3
"""Build and run RISC-V64 Linux test cases in the pinned cross-tool image.

EvoCC has no RISC-V runner on the host. Each run starts one container from
evo-riscv64-probe:20261028 (docs/design/riscv64-linux.md, Sections 5.2 and
5.8) and executes every case of one manifest in it, because a container
start costs about a second. RISC-V programs run only under qemu-riscv64 in
that container, never on the host.

  python3 tools/riscv64/lane.py run MANIFEST [--work DIR]

The lane copies the case inputs into DIR and mounts only DIR at /work.
DIR defaults to target/riscv64-lane/<manifest file stem>. At the start of
each run the lane deletes a DIR that an earlier run made and refuses any
other nonempty DIR, so concurrent runs need distinct directories. The
manifest, its inputs and DIR must resolve inside the repository.

Manifest: a JSON object with "schema": "evocc-riscv64-lane-v1", an optional
"description" and "cases", a list of objects with these fields:

  name          unique; letters, digits, '.', '_' and '-'
  description   optional text
  units         .s and .c files: a path, or {path, compiler, assembler,
                flags, audit, shared}; paths are relative to the manifest
  headers       files copied beside the units for quoted includes
  compiler      default compiler of the .c units: gcc or clang (gcc)
  assembler     default assembler of the .s units: gnu or llvm (gnu)
  link          false stops after the objects and their audit (true)
  link_flags    arguments after the objects in the link command
  mode          static, pie or shared (static); a pie program is linked -pie
                and a shared case puts its shared units in libcase.so
  args          program arguments
  timeout       run timeout in seconds (10)
  expect        {exit, signal, stdout, stdout_file, stderr_contains,
                failing_step, offenses}

Commands, run in the case directory:

  gcc     riscv64-linux-gnu-gcc-14 -march=rv64gc -mabi=lp64d -O2 FLAGS -c
  clang   clang-19 --target=riscv64-linux-gnu -march=rv64gc -mabi=lp64d
          -O2 FLAGS -c
  gnu     riscv64-linux-gnu-as -march=rv64gc -mabi=lp64d FLAGS
  llvm    clang-19 --target=riscv64-linux-gnu -march=rv64gc -mabi=lp64d
          -c FLAGS
  link    riscv64-linux-gnu-gcc-14 -static OBJECTS LINK_FLAGS -o CASE.exe
          mode pie: -pie in place of -static
          mode shared: riscv64-linux-gnu-gcc-14 -shared SHARED_OBJECTS
          -o libcase.so, then -pie OTHER_OBJECTS -L. -lcase
          -Wl,-rpath,$ORIGIN LINK_FLAGS -o CASE.exe
  run     qemu-riscv64 CASE.exe ARGS
          mode pie or shared: qemu-riscv64 -L /usr/riscv64-linux-gnu CASE.exe ARGS
  audit   riscv64-linux-gnu-objdump -d -M no-aliases OBJECT
          riscv64-linux-gnu-readelf -A OBJECT

A .c unit that names an assembler is compiled with -S instead of -c, and
that assembler assembles the result. The flags of a .c unit follow -O2
and can override it. In mode pie or shared a .c unit gets -fPIE, and -fPIC
when it is shared, before its own flags.

Expectations. Without failing_step, every step must succeed and the run
must end with exit (default 0) or with signal, a Linux signal name such
as "SIGTRAP". stdout or stdout_file gives the exact standard output. With
failing_step, for example "assemble:x.s", that compile, assemble or link
step must exit nonzero (or with exit), and no later step runs.
stderr_contains applies to the expected step. offenses lists the expected
audit offense names in order; the default is none.

Audit. Each instruction of a unit object must belong to RV64I, M, A, F, D,
Zicsr, Zifencei or C. A .s unit that contains ".option norvc" and no
".option rvc" admits no 16-bit instruction. Data, undecoded words and zero
bytes in an executable section are offenses. Tag_RISCV_arch must name only
these extensions and zmmul, zaamo and zalrsc, which M and A imply. The
audit reads unit objects, not the linked C library.

Output: one JSON object per case on standard output, in manifest order:

  case, pass, failures   pass is true only when failures is empty
  image                  the image name and its checked digest
  directory              the case directory on the host
  sources                SHA-256 of each copied input
  steps                  step, argv, exit, signal, status, timed_out,
                         missing_tool, seconds, stdout (listing for a
                         disassembly), stderr, outputs (SHA-256 by path)
  audits                 object, unit, compressed, arch,
                         instruction_count, compressed_count, offenses
  offenses               name, kind, reason; an instruction offense also
                         has section, symbol, address, encoding, operands

exit is the exit status or null. signal is the Linux signal name or null.
status is the shell status: the exit status, or 128 plus the signal
number. Thus ebreak gives signal "SIGTRAP" and status 133, and a main that
returns 133 gives exit 133 and status 133.

Exit status: 0 when every case passes. 1 when a case fails; a missing
tool, a timeout, low disk space, another image or a container failure is
a failure. 2 for an invalid manifest or work directory.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import resource
import shutil
import signal
import subprocess
import sys
import time
from typing import NamedTuple
import uuid

# Inside the container this file is /work/lane.py; no repository exists there.
ROOT = Path(__file__).resolve().parent.parent.parent

SCHEMA = "evocc-riscv64-lane-v1"
PLAN_SCHEMA = "evocc-riscv64-lane-plan-v1"
RESULT_SCHEMA = "evocc-riscv64-lane-results-v1"

# Design Section 5.2 pins the image by its index digest.
IMAGE = "evo-riscv64-probe:20261028"
IMAGE_DIGEST = "sha256:c9e7d70fb97264c21dd1a3b24657d5fceab0aca88e2a59f92fe876d3f8c09a79"
CONTAINER = "/usr/local/bin/container"
# Design Section 5.8 measured the probes with these limits.
CONTAINER_LIMITS = ["--platform", "linux/arm64", "--network", "none",
                    "--cpus", "2", "--memory", "2G"]
GUEST = "/work"
MARKER = ".riscv64-lane"

ISA = ["-march=rv64gc", "-mabi=lp64d"]
COMPILERS = {
    "gcc": ["riscv64-linux-gnu-gcc-14", *ISA],
    "clang": ["clang-19", "--target=riscv64-linux-gnu", *ISA],
}
ASSEMBLERS = {
    "gnu": ["riscv64-linux-gnu-as", *ISA],
    "llvm": ["clang-19", "--target=riscv64-linux-gnu", *ISA, "-c"],
}
OPTIMIZATION = ["-O2"]
LINKER = ["riscv64-linux-gnu-gcc-14", "-static"]
PIE_LINKER = ["riscv64-linux-gnu-gcc-14", "-pie"]
SHARED_LINKER = ["riscv64-linux-gnu-gcc-14", "-shared"]
MODES = ("static", "pie", "shared")
SHARED_LIBRARY = "libcase.so"
#: The cross sysroot that holds the dynamic loader and the C library.
SYSROOT = "/usr/riscv64-linux-gnu"
DISASSEMBLER = ["riscv64-linux-gnu-objdump", "-d", "-M", "no-aliases"]
ATTRIBUTES = ["riscv64-linux-gnu-readelf", "-A"]
EMULATOR = ["qemu-riscv64"]

BUILD_TIMEOUT = 120
RUN_TIMEOUT = 10
MAX_TIMEOUT = 3600
# The guest enforces each step timeout; this margin covers the container start.
CONTAINER_MARGIN = 120
TEXT_LIMIT = 64 * 1024
# A program that writes without end stops here instead of filling the disk.
FILE_LIMIT = 64 * 1024 * 1024
# AGENTS.md: start nothing below 25 GiB of free disk.
MIN_FREE_BYTES = 25 * 1024 ** 3

# The guest is Linux even when the host is macOS, whose numbers differ.
LINUX_SIGNALS = {
    1: "SIGHUP", 2: "SIGINT", 3: "SIGQUIT", 4: "SIGILL", 5: "SIGTRAP",
    6: "SIGABRT", 7: "SIGBUS", 8: "SIGFPE", 9: "SIGKILL", 10: "SIGUSR1",
    11: "SIGSEGV", 12: "SIGUSR2", 13: "SIGPIPE", 14: "SIGALRM", 15: "SIGTERM",
    16: "SIGSTKFLT", 17: "SIGCHLD", 18: "SIGCONT", 19: "SIGSTOP", 20: "SIGTSTP",
    21: "SIGTTIN", 22: "SIGTTOU", 23: "SIGURG", 24: "SIGXCPU", 25: "SIGXFSZ",
    26: "SIGVTALRM", 27: "SIGPROF", 28: "SIGWINCH", 29: "SIGIO", 30: "SIGPWR",
    31: "SIGSYS",
}

NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}")
FILE_NAME = re.compile(r"[A-Za-z0-9_][A-Za-z0-9._+-]*")
TOP_FIELDS = ("schema", "description", "cases")
CASE_FIELDS = ("name", "description", "units", "headers", "compiler", "assembler",
               "link", "link_flags", "mode", "args", "timeout", "expect")
UNIT_FIELDS = ("path", "compiler", "assembler", "flags", "audit", "shared")
EXPECT_FIELDS = ("exit", "signal", "stdout", "stdout_file", "stderr_contains",
                 "failing_step", "offenses")


class ManifestError(ValueError):
    """The manifest or the work directory cannot describe a run."""


class Unit(NamedTuple):
    path: Path
    kind: str
    compiler: str | None
    assembler: str | None
    flags: tuple[str, ...]
    audit: bool
    norvc: bool
    shared: bool = False

    @property
    def name(self) -> str:
        return self.path.name


class Step(NamedTuple):
    id: str
    kind: str
    argv: tuple[str, ...]
    timeout: float
    stdout: str
    stderr: str
    outputs: tuple[str, ...] = ()
    unit: Unit | None = None


class Expect(NamedTuple):
    failing_step: str | None
    exit: int | None
    signal: str | None
    stdout: bytes | None
    stderr_contains: str | None
    offenses: tuple[str, ...]


class Case(NamedTuple):
    name: str
    units: tuple[Unit, ...]
    headers: tuple[Path, ...]
    link: bool
    link_flags: tuple[str, ...]
    args: tuple[str, ...]
    timeout: float
    steps: tuple[Step, ...]
    expect: Expect


# --------------------------------------------------------------------------
# Manifest
# --------------------------------------------------------------------------


def require(condition: object, message: str) -> None:
    if not condition:
        raise ManifestError(message)


def unique_keys(pairs):
    """Reject a repeated key; json.loads would keep only the last value."""
    result = {}
    for key, value in pairs:
        require(key not in result, f"duplicate field {key!r}")
        result[key] = value
    return result


def check_fields(where: str, value: object, allowed, required=()) -> None:
    require(isinstance(value, dict), f"{where} must be an object")
    for key in sorted(value):
        require(key in allowed, f"{where} has an unknown field {key!r}")
    for key in required:
        require(key in value, f"{where} needs {key!r}")


def choice(where: str, value: object, options) -> str:
    require(isinstance(value, str) and value in options, f"{where} must be one of {sorted(options)}")
    return value


def strings(where: str, value: object) -> tuple[str, ...]:
    require(isinstance(value, list) and all(isinstance(item, str) for item in value),
            f"{where} must be a list of strings")
    return tuple(value)


def boolean(where: str, value: object) -> bool:
    require(isinstance(value, bool), f"{where} must be true or false")
    return value


def status_number(where: str, value: object) -> int:
    require(isinstance(value, int) and not isinstance(value, bool) and 0 <= value <= 255,
            f"{where} must be an exit status from 0 to 255")
    return value


def inside(path: Path, root: Path) -> bool:
    return path == root or path.is_relative_to(root)


def input_file(where: str, value: object, base: Path, root: Path) -> Path:
    require(isinstance(value, str) and value, f"{where} must be a path")
    path = (base / value).resolve()
    require(inside(path, root), f"{where} {value} is outside {root}")
    require(path.is_file(), f"{where} {value} is not a file")
    require(FILE_NAME.fullmatch(path.name), f"{where} {path.name} is not a plain file name")
    return path


def requests_norvc(source: str) -> bool:
    """Whether a .s unit asks for uncompressed code in the whole object.

    The check reads directives, not the object, so a unit that switches
    compression back on with .option rvc admits 16-bit instructions.
    """
    options = set()
    for line in source.splitlines():
        for statement in line.split("#", 1)[0].split(";"):
            words = statement.replace(",", " ").split()
            if len(words) == 2 and words[0] == ".option":
                options.add(words[1])
    return "norvc" in options and "rvc" not in options


def load_unit(where: str, value: object, case: dict, base: Path, root: Path) -> Unit:
    if isinstance(value, str):
        value = {"path": value}
    check_fields(where, value, UNIT_FIELDS, ("path",))
    path = input_file(f"{where}.path", value["path"], base, root)
    kind = path.suffix[1:]
    require(kind in ("c", "s"), f"{where} {path.name} is neither a .c nor a .s file")
    flags = strings(f"{where}.flags", value.get("flags", []))
    audit = boolean(f"{where}.audit", value.get("audit", True))
    shared = boolean(f"{where}.shared", value.get("shared", False))
    if kind == "c":
        compiler = choice(f"{where}.compiler", value.get("compiler", case.get("compiler", "gcc")), COMPILERS)
        assembler = value.get("assembler")
        if assembler is not None:
            choice(f"{where}.assembler", assembler, ASSEMBLERS)
        norvc = False
    else:
        require("compiler" not in value, f"{where} is assembly and takes no compiler")
        compiler = None
        assembler = choice(f"{where}.assembler", value.get("assembler", case.get("assembler", "gnu")),
                           ASSEMBLERS)
        norvc = requests_norvc(path.read_text(errors="replace"))
    return Unit(path, kind, compiler, assembler, flags, audit, norvc, shared)


def plan_steps(name: str, units, link: bool, link_flags, args, timeout,
               mode: str = "static") -> tuple[Step, ...]:
    """The commands of one case, in the order the guest runs them."""
    steps: list[Step] = []

    def add(kind, target, argv, outputs=(), step_timeout=BUILD_TIMEOUT, stdout=None, unit=None):
        index = len(steps) + 1
        steps.append(Step(f"{kind}:{target}" if target else kind, kind, tuple(argv), step_timeout,
                          stdout or f"log/{index:02d}.out", f"log/{index:02d}.err",
                          tuple(outputs), unit))

    objects = []
    for unit in units:
        source, obj = f"src/{unit.name}", f"obj/{unit.path.stem}.o"
        position = [] if mode == "static" else ["-fPIC" if unit.shared else "-fPIE"]
        if unit.kind == "s":
            add("assemble", unit.name, [*ASSEMBLERS[unit.assembler], *unit.flags, source, "-o", obj], [obj])
        elif unit.assembler is None:
            add("compile", unit.name,
                [*COMPILERS[unit.compiler], *OPTIMIZATION, *position, *unit.flags, "-c", source, "-o", obj],
                [obj])
        else:
            assembly = f"asm/{unit.path.stem}.s"
            add("compile", unit.name,
                [*COMPILERS[unit.compiler], *OPTIMIZATION, *position, *unit.flags, "-S", source, "-o",
                 assembly],
                [assembly])
            add("assemble", Path(assembly).name, [*ASSEMBLERS[unit.assembler], assembly, "-o", obj], [obj])
        objects.append((unit, obj))
    for unit, obj in objects:
        if unit.audit:
            add("disassemble", Path(obj).name, [*DISASSEMBLER, obj], stdout=f"{obj}.dis", unit=unit)
            add("attributes", Path(obj).name, [*ATTRIBUTES, obj], unit=unit)
    if link:
        executable = f"{name}.exe"
        if mode == "shared":
            add("link", SHARED_LIBRARY,
                [*SHARED_LINKER, *(obj for unit, obj in objects if unit.shared), "-o", SHARED_LIBRARY],
                [SHARED_LIBRARY])
            add("link", None,
                [*PIE_LINKER, *(obj for unit, obj in objects if not unit.shared), "-L.", "-lcase",
                 "-Wl,-rpath,$ORIGIN", *link_flags, "-o", executable],
                [executable])
        else:
            linker = LINKER if mode == "static" else PIE_LINKER
            add("link", None, [*linker, *(obj for _, obj in objects), *link_flags, "-o", executable],
                [executable])
        emulator = EMULATOR if mode == "static" else [*EMULATOR, "-L", SYSROOT]
        add("run", None, [*emulator, executable, *args], step_timeout=timeout)
    return tuple(steps)


def load_expect(where: str, value: object, steps, link: bool, base: Path, root: Path) -> Expect:
    check_fields(where, value, EXPECT_FIELDS)
    failing = value.get("failing_step")
    exit_status = value.get("exit")
    expected_signal = value.get("signal")
    stdout, stdout_file = value.get("stdout"), value.get("stdout_file")
    stderr_contains = value.get("stderr_contains")
    require(stderr_contains is None or isinstance(stderr_contains, str),
            f"{where}.stderr_contains must be text")
    require(stdout is None or stdout_file is None, f"{where} names both stdout and stdout_file")
    if failing is not None:
        builds = [step.id for step in steps if step.kind in ("compile", "assemble", "link")]
        require(failing in builds, f"{where}.failing_step must be one of {builds}")
        require(expected_signal is None and stdout is None and stdout_file is None,
                f"{where}: a failing build step has no signal or stdout to expect")
        if exit_status is not None:
            require(status_number(f"{where}.exit", exit_status) != 0, f"{where}.exit of a failing step is 0")
    elif not link:
        require(exit_status is None and expected_signal is None and stdout is None and stdout_file is None
                and stderr_contains is None, f"{where}: a case without a link has no run to expect")
    else:
        require(exit_status is None or expected_signal is None, f"{where} names both exit and signal")
        if expected_signal is None:
            exit_status = status_number(f"{where}.exit", 0 if exit_status is None else exit_status)
        else:
            choice(f"{where}.signal", expected_signal, LINUX_SIGNALS.values())
    if stdout_file is not None:
        stdout = input_file(f"{where}.stdout_file", stdout_file, base, root).read_bytes()
    elif stdout is not None:
        require(isinstance(stdout, str), f"{where}.stdout must be text")
        stdout = stdout.encode()
    offenses = strings(f"{where}.offenses", value.get("offenses", []))
    return Expect(failing, exit_status, expected_signal, stdout, stderr_contains, offenses)


def load_case(where: str, value: object, base: Path, root: Path) -> Case:
    check_fields(where, value, CASE_FIELDS, ("name", "units"))
    name = value["name"]
    require(isinstance(name, str) and NAME.fullmatch(name), f"{where}.name must match {NAME.pattern}")
    where = f"case {name}"
    choice(f"{where}.compiler", value.get("compiler", "gcc"), COMPILERS)
    choice(f"{where}.assembler", value.get("assembler", "gnu"), ASSEMBLERS)
    listed = value["units"]
    require(isinstance(listed, list) and listed, f"{where}.units must be a nonempty list")
    units = tuple(load_unit(f"{where}.units[{index}]", item, value, base, root)
                  for index, item in enumerate(listed))
    headers = tuple(input_file(f"{where}.headers[{index}]", item, base, root)
                    for index, item in enumerate(strings(f"{where}.headers", value.get("headers", []))))
    names = [unit.name for unit in units] + [header.name for header in headers]
    require(len(set(names)) == len(names), f"{where} copies two files with one name")
    stems = [unit.path.stem for unit in units]
    require(len(set(stems)) == len(stems), f"{where} has two units with one object name")
    link = boolean(f"{where}.link", value.get("link", True))
    link_flags = strings(f"{where}.link_flags", value.get("link_flags", []))
    args = strings(f"{where}.args", value.get("args", []))
    mode = choice(f"{where}.mode", value.get("mode", "static"), MODES)
    require(link or not (link_flags or args), f"{where} has link_flags or args but no link")
    shared = [unit for unit in units if unit.shared]
    if mode == "shared":
        require(link and shared and len(shared) < len(units),
                f"{where} in mode shared needs a link, a shared unit and a unit that is not shared")
    else:
        require(not shared, f"{where} has a shared unit and is not in mode shared")
    timeout = value.get("timeout", RUN_TIMEOUT)
    require(isinstance(timeout, (int, float)) and not isinstance(timeout, bool)
            and 0 < timeout <= MAX_TIMEOUT, f"{where}.timeout must be from 0 to {MAX_TIMEOUT} seconds")
    steps = plan_steps(name, units, link, link_flags, args, timeout, mode)
    expect = load_expect(f"{where}.expect", value.get("expect", {}), steps, link, base, root)
    return Case(name, units, headers, link, link_flags, args, timeout, steps, expect)


def load_manifest(path: Path, root: Path) -> list[Case]:
    path = path.resolve()
    require(inside(path, root), f"manifest {path} is outside {root}")
    try:
        document = json.loads(path.read_text(), object_pairs_hook=unique_keys)
    except OSError as error:
        raise ManifestError(f"cannot read manifest {path}: {error.strerror}") from error
    except ValueError as error:
        raise ManifestError(f"manifest {path} is not JSON: {error}") from error
    check_fields("manifest", document, TOP_FIELDS, ("schema", "cases"))
    require(document["schema"] == SCHEMA, f"manifest schema must be {SCHEMA!r}")
    listed = document["cases"]
    require(isinstance(listed, list) and listed, "manifest cases must be a nonempty list")
    cases = [load_case(f"cases[{index}]", item, path.parent, root) for index, item in enumerate(listed)]
    names = [case.name for case in cases]
    require(len(set(names)) == len(names), "manifest has two cases with one name")
    return cases


# --------------------------------------------------------------------------
# Host side
# --------------------------------------------------------------------------


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def tail(text: str, limit: int = 600) -> str:
    text = text.strip()
    return text if len(text) <= limit else "..." + text[-limit:]


def read_bytes(path: Path) -> bytes:
    try:
        return path.read_bytes()
    except FileNotFoundError:
        return b""


def read_text(path: Path, limit: int | None = TEXT_LIMIT) -> str:
    try:
        with open(path, "rb") as handle:
            data = handle.read() if limit is None else handle.read(limit + 1)
    except FileNotFoundError:
        return ""
    if limit is not None and len(data) > limit:
        rest = path.stat().st_size - limit
        return data[:limit].decode(errors="replace") + f"\n[lane: {rest} more bytes in {path.name}]"
    return data.decode(errors="replace")


def work_directory(manifest: Path, work: Path | None, root: Path) -> Path:
    if work is None:
        work = root / "target" / "riscv64-lane" / manifest.stem
    work = work.resolve()
    require(inside(work, root) and work != root, f"work directory {work} must be inside {root}")
    require(":" not in str(work), f"work directory {work} has a ':', which the mount syntax forbids")
    return work


def plan_document(cases) -> dict:
    return {"schema": PLAN_SCHEMA, "cases": [
        {"name": case.name, "directory": f"cases/{case.name}",
         "steps": [{"id": step.id, "argv": list(step.argv), "timeout": step.timeout,
                    "stdout": step.stdout, "stderr": step.stderr} for step in case.steps]}
        for case in cases]}


def prepare(work: Path, cases, plan: bytes, manifest: Path) -> None:
    """Copy the inputs into a fresh work directory, the only container mount."""
    for path in (manifest, *(unit.path for case in cases for unit in case.units),
                 *(header for case in cases for header in case.headers)):
        require(not path.resolve().is_relative_to(work), f"input {path} is inside the work directory")
    if work.exists():
        require(work.is_dir(), f"work directory {work} is not a directory")
        if (work / MARKER).is_file():
            shutil.rmtree(work)
        else:
            require(not any(work.iterdir()), f"work directory {work} is not empty and has no {MARKER}")
    work.mkdir(parents=True, exist_ok=True)
    (work / MARKER).write_text("The riscv64 lane deletes this directory at the start of each run.\n")
    shutil.copyfile(Path(__file__).resolve(), work / "lane.py")
    for case in cases:
        directory = work / "cases" / case.name
        for name in ("src", "asm", "obj", "log"):
            (directory / name).mkdir(parents=True)
        for path in (*(unit.path for unit in case.units), *case.headers):
            shutil.copyfile(path, directory / "src" / path.name)
    (work / "plan.json").write_bytes(plan)


def free_space_failure(path: Path) -> str | None:
    free = shutil.disk_usage(path).free
    if free < MIN_FREE_BYTES:
        return f"free disk {free / 1024 ** 3:.1f} GiB is below {MIN_FREE_BYTES // 1024 ** 3} GiB"
    return None


def image_identity() -> tuple[str | None, str | None]:
    """The digest of the local image and a failure when it is not the pin."""
    try:
        process = subprocess.run([CONTAINER, "image", "inspect", IMAGE],
                                 capture_output=True, text=True, timeout=120)
    except FileNotFoundError:
        return None, f"container tool {CONTAINER} is missing"
    except subprocess.TimeoutExpired:
        return None, "container image inspect timed out"
    if process.returncode != 0:
        return None, f"container image inspect exited {process.returncode}: {tail(process.stderr)}"
    try:
        digest = json.loads(process.stdout)[0]["configuration"]["descriptor"]["digest"]
    except (ValueError, LookupError, TypeError):
        return None, "container image inspect printed no image digest"
    if digest != IMAGE_DIGEST:
        return digest, f"image {IMAGE} has digest {digest}, not the pinned {IMAGE_DIGEST}"
    return digest, None


def container_argv(work: Path, name: str) -> list[str]:
    return [CONTAINER, "run", "--rm", "--name", name, *CONTAINER_LIMITS,
            "-v", f"{work}:{GUEST}", IMAGE,
            "python3", "-I", "-B", f"{GUEST}/lane.py", "guest", f"{GUEST}/plan.json"]


def run_container(work: Path, timeout: float) -> str | None:
    name = f"evocc-riscv64-lane-{uuid.uuid4().hex[:12]}"
    try:
        process = subprocess.run(container_argv(work, name), capture_output=True, text=True,
                                 timeout=timeout)
    except FileNotFoundError:
        return f"container tool {CONTAINER} is missing"
    except subprocess.TimeoutExpired:
        try:
            subprocess.run([CONTAINER, "stop", name], capture_output=True, timeout=120)
        except (OSError, subprocess.TimeoutExpired):
            pass
        return f"container run timed out after {timeout:g} s"
    if process.returncode != 0:
        return f"container run exited {process.returncode}: {tail(process.stderr)}"
    return None


ROW_TYPES = {"id": (str,), "exit": (int, type(None)), "signal": (int, type(None)),
             "status": (int, type(None)), "timed_out": (bool,), "missing_tool": (bool,),
             "seconds": (int, float)}


def valid_rows(rows: object) -> bool:
    return isinstance(rows, list) and all(
        isinstance(row, dict) and all(isinstance(row.get(key), types) for key, types in ROW_TYPES.items())
        for row in rows)


def read_results(work: Path, plan: bytes) -> tuple[dict, str | None]:
    try:
        results = json.loads((work / "results.json").read_text())
    except (OSError, ValueError):
        return {}, "the guest wrote no results"
    if (not isinstance(results, dict) or results.get("schema") != RESULT_SCHEMA
            or results.get("plan_sha256") != sha256_bytes(plan)
            or not isinstance(results.get("cases"), dict)
            or not all(valid_rows(rows) for rows in results["cases"].values())):
        return {}, "the results do not belong to this plan"
    return results["cases"], None if results.get("complete") is True else "the guest stopped early"


# --------------------------------------------------------------------------
# Comparison
# --------------------------------------------------------------------------


def signal_name(number: int | None) -> str | None:
    if number is None:
        return None
    return LINUX_SIGNALS.get(number, f"signal {number}")


def outcome(row: dict) -> str:
    if row["signal"] is not None:
        return f"was killed by {signal_name(row['signal'])}"
    return f"exited {row['exit']}"


def succeeded(row: dict | None) -> bool:
    return (row is not None and row["exit"] == 0 and not row["timed_out"]
            and not row["missing_tool"])


def first_difference(actual: bytes, expected: bytes) -> str:
    got, want = actual.splitlines(), expected.splitlines()
    for line, (left, right) in enumerate(zip(got, want), 1):
        if left != right:
            return f"differs at line {line}: {left!r}, expected {right!r}"
    if len(got) != len(want):
        return f"has {len(got)} lines, expected {len(want)}"
    return "differs in line endings"


def run_failures(step: Step, row: dict, expect: Expect, directory: Path, stderr: str) -> list[str]:
    problems = []
    if expect.signal is not None:
        if signal_name(row["signal"]) != expect.signal:
            problems.append(f"run {outcome(row)}, expected {expect.signal}")
    elif row["signal"] is not None or row["exit"] != expect.exit:
        problems.append(f"run {outcome(row)}, expected exit {expect.exit}")
    if expect.stdout is not None:
        actual = read_bytes(directory / step.stdout)
        if actual != expect.stdout:
            problems.append("run stdout " + first_difference(actual, expect.stdout))
    if expect.stderr_contains is not None and expect.stderr_contains not in stderr:
        problems.append(f"run stderr lacks {expect.stderr_contains!r}")
    return problems


def step_failures(step: Step, row: dict, expect: Expect, directory: Path) -> list[str]:
    if row["missing_tool"]:
        return [f"{step.id}: {step.argv[0]} is missing or cannot start in the image"]
    if row["timed_out"]:
        return [f"{step.id}: timed out after {step.timeout:g} s"]
    stderr = read_text(directory / step.stderr)
    if step.id == expect.failing_step:
        if row["signal"] is not None or row["exit"] == 0:
            return [f"{step.id}: {outcome(row)}, expected a failure exit"]
        problems = []
        if expect.exit is not None and row["exit"] != expect.exit:
            problems.append(f"{step.id}: {outcome(row)}, expected exit {expect.exit}")
        if expect.stderr_contains is not None and expect.stderr_contains not in stderr:
            problems.append(f"{step.id}: stderr lacks {expect.stderr_contains!r}")
        return problems
    if step.kind == "run":
        return run_failures(step, row, expect, directory, stderr)
    if not succeeded(row):
        return [f"{step.id}: {outcome(row)}"]
    return []


def step_record(step: Step, row: dict, directory: Path) -> dict:
    record = {"step": step.id, "argv": list(step.argv), "exit": row["exit"],
              "signal": signal_name(row["signal"]), "status": row["status"],
              "timed_out": row["timed_out"], "missing_tool": row["missing_tool"],
              "seconds": row["seconds"]}
    if step.kind == "disassemble":
        record["listing"] = step.stdout
    else:
        record["stdout"] = read_text(directory / step.stdout)
    record["stderr"] = read_text(directory / step.stderr)
    if step.outputs:
        record["outputs"] = {path: sha256_file(directory / path) for path in step.outputs
                             if succeeded(row) and (directory / path).is_file()}
    return record


def case_audits(case: Case, rows: dict, directory: Path) -> list[dict]:
    audits = []
    attributes = {step.argv[-1]: step for step in case.steps if step.kind == "attributes"}
    for step in case.steps:
        if step.kind != "disassemble":
            continue
        obj = step.argv[-1]
        if not (succeeded(rows.get(step.id)) and succeeded(rows.get(attributes[obj].id))):
            continue
        audits.append(audit_object(obj, step.unit, read_text(directory / step.stdout, None),
                                   read_text(directory / attributes[obj].stdout)))
    return audits


def evaluate(case: Case, rows: list, work: Path, failure: str | None, digest: str | None) -> dict:
    """Compare the guest's rows of one case with its expectation."""
    directory = work / "cases" / case.name
    by_id = {row["id"]: row for row in rows}
    failures = [failure] if failure else []
    steps = []
    for step in case.steps:
        row = by_id.get(step.id)
        if row is None:
            break
        steps.append(step_record(step, row, directory))
        failures += step_failures(step, row, case.expect, directory)
    final = case.expect.failing_step or case.steps[-1].id
    if final not in by_id and not failures:
        failures.append(f"{final} did not run")
    audits = case_audits(case, by_id, directory)
    found = [offense["name"] for audit in audits for offense in audit["offenses"]]
    if found != list(case.expect.offenses):
        failures.append(f"audit offenses {found} differ from the expected {list(case.expect.offenses)}")
    sources = {f"src/{path.name}": sha256_file(path)
               for path in (*(unit.path for unit in case.units), *case.headers)}
    return {"case": case.name, "pass": not failures, "failures": failures,
            "image": f"{IMAGE}@{digest}" if digest else IMAGE, "directory": str(directory),
            "sources": sources, "steps": steps, "audits": audits}


def run(manifest: Path, work: Path | None, root: Path) -> int:
    cases = load_manifest(manifest, root)
    work = work_directory(manifest, work, root)
    plan = json.dumps(plan_document(cases), indent=1).encode()
    digest, failure = None, free_space_failure(root)
    if failure is None:
        prepare(work, cases, plan, manifest)
        digest, failure = image_identity()
    rows: dict = {}
    if failure is None:
        timeout = sum(step.timeout for case in cases for step in case.steps) + CONTAINER_MARGIN
        failure = run_container(work, timeout)
        rows, result_failure = read_results(work, plan)
        failure = failure or result_failure
    passed = 0
    for case in cases:
        record = evaluate(case, rows.get(case.name, []), work, failure, digest)
        print(json.dumps(record), flush=True)
        passed += record["pass"]
    print(f"riscv64 lane: {passed} of {len(cases)} cases passed in {manifest}", file=sys.stderr)
    return 0 if passed == len(cases) else 1


# --------------------------------------------------------------------------
# ISA audit (design Section 5.6)
# --------------------------------------------------------------------------

RV64I = frozenset("""
    lui auipc jal jalr beq bne blt bge bltu bgeu lb lh lw ld lbu lhu lwu sb sh sw sd
    addi slti sltiu xori ori andi slli srli srai add sub sll slt sltu xor srl sra or and
    addiw slliw srliw sraiw addw subw sllw srlw sraw fence fence.tso ecall ebreak
    """.split())
ZICSR = frozenset("csrrw csrrs csrrc csrrwi csrrsi csrrci".split())
ZIFENCEI = frozenset(["fence.i"])
RV64M = frozenset("mul mulh mulhsu mulhu div divu rem remu mulw divw divuw remw remuw".split())
RV64A = frozenset(f"{operation}.{width}" for width in "wd" for operation in
                  "lr sc amoswap amoadd amoxor amoand amoor amomin amomax amominu amomaxu".split())
RV64F = frozenset("""
    flw fsw fmadd.s fmsub.s fnmsub.s fnmadd.s fadd.s fsub.s fmul.s fdiv.s fsqrt.s
    fsgnj.s fsgnjn.s fsgnjx.s fmin.s fmax.s fcvt.w.s fcvt.wu.s fcvt.l.s fcvt.lu.s
    fmv.x.w feq.s flt.s fle.s fclass.s fcvt.s.w fcvt.s.wu fcvt.s.l fcvt.s.lu fmv.w.x
    """.split())
RV64D = frozenset("""
    fld fsd fmadd.d fmsub.d fnmsub.d fnmadd.d fadd.d fsub.d fmul.d fdiv.d fsqrt.d
    fsgnj.d fsgnjn.d fsgnjx.d fmin.d fmax.d fcvt.s.d fcvt.d.s feq.d flt.d fle.d fclass.d
    fcvt.w.d fcvt.wu.d fcvt.l.d fcvt.lu.d fmv.x.d fcvt.d.w fcvt.d.wu fcvt.d.l fcvt.d.lu fmv.d.x
    """.split())
RV64GC_32 = RV64I | ZICSR | ZIFENCEI | RV64M | RV64A | RV64F | RV64D
RV64C = frozenset("""
    c.addi4spn c.fld c.lw c.ld c.fsd c.sw c.sd c.nop c.addi c.addiw c.li c.addi16sp
    c.lui c.srli c.srai c.andi c.sub c.xor c.or c.and c.subw c.addw c.j c.beqz c.bnez
    c.slli c.fldsp c.lwsp c.ldsp c.jr c.mv c.ebreak c.jalr c.add c.fsdsp c.swsp c.sdsp
    """.split())
RV64GC_EXTENSIONS = frozenset("i m a f d c zicsr zifencei zmmul zaamo zalrsc".split())
ORDERING = (".aqrl", ".aq", ".rl")

SECTION_LINE = re.compile(r"Disassembly of section (\S+):")
SYMBOL_LINE = re.compile(r"([0-9a-f]+) <(.*)>:")
INSTRUCTION_LINE = re.compile(r"\s*([0-9a-f]+):\t([0-9a-f]+)\s+(\S+)[ \t]*(.*)")
FILE_LINE = re.compile(r".*:\s+file format \S+")
ARCH_ATTRIBUTE = re.compile(r'Tag_RISCV_arch: "([^"]*)"')


def parse_listing(text: str) -> list[dict]:
    """The entries of an objdump -d listing, with zero runs and unread lines."""
    entries = []
    section = symbol = None
    next_address = 0
    for line in text.splitlines():
        if not line.strip() or FILE_LINE.fullmatch(line):
            continue
        match = SECTION_LINE.fullmatch(line)
        if match:
            section, symbol, next_address = match[1], None, 0
            continue
        match = SYMBOL_LINE.fullmatch(line)
        if match:
            symbol, next_address = match[2], int(match[1], 16)
            continue
        entry = {"section": section, "symbol": symbol, "address": hex(next_address),
                 "encoding": "", "name": line.strip(), "operands": ""}
        match = INSTRUCTION_LINE.fullmatch(line)
        if match:
            address = int(match[1], 16)
            entry.update(address=hex(address), encoding=match[2], name=match[3], operands=match[4])
            next_address = address + len(match[2]) // 2
        elif line.strip() != "...":
            entry["name"] = "?"
            entry["operands"] = line.strip()
        entries.append(entry)
    return entries


def base_mnemonic(name: str) -> str:
    """Drop the ordering suffix of an atomic: amoadd.w.aqrl reads as amoadd.w."""
    for suffix in ORDERING:
        if name.endswith(suffix) and name[:-len(suffix)] in RV64A:
            return name[:-len(suffix)]
    return name


def classify(entry: dict, compressed_allowed: bool) -> tuple[str, str] | None:
    """The kind and reason of an offense, or None for an admitted instruction."""
    name, width = entry["name"], len(entry["encoding"]) * 4
    if name == "...":
        return "zero-fill", "zero bytes in an executable section"
    if name == "?":
        return "unparsed", "the lane cannot read this listing line"
    if name.startswith("."):
        return "undecoded", "data or a word that does not decode as an RV64GC instruction"
    if width == 16:
        if not compressed_allowed:
            return "compressed", "16-bit instruction in a unit that requests .option norvc"
        return None if name in RV64C else ("extension", "compressed instruction outside RV64C")
    if width == 32:
        return None if base_mnemonic(name) in RV64GC_32 else ("extension", "instruction outside RV64GC")
    return "encoding", f"{width}-bit encoding"


def arch_extensions(arch: str) -> list[str] | None:
    """Extension names of a Tag_RISCV_arch string, or None if it is not RV64."""
    if not arch.startswith("rv64"):
        return None
    names = []
    for token in arch[4:].split("_"):
        if token[:1] in ("z", "s", "x"):
            names.append(re.sub(r"\d+(p\d+)?$", "", token))
        else:
            names += re.findall(r"([a-z])(?:\d+(?:p\d+)?)?", token)
    if "g" in names:
        names = [name for name in names if name != "g"] + ["i", "m", "a", "f", "d", "zicsr", "zifencei"]
    return names


def audit_attributes(text: str) -> tuple[str | None, list[dict]]:
    match = ARCH_ATTRIBUTE.search(text)
    if not match:
        return None, [{"kind": "attribute", "name": "Tag_RISCV_arch",
                       "reason": "the object has no Tag_RISCV_arch attribute"}]
    names = arch_extensions(match[1])
    if names is None:
        return match[1], [{"kind": "attribute", "name": match[1], "reason": "not an RV64 architecture"}]
    return match[1], [{"kind": "attribute", "name": name,
                       "reason": "Tag_RISCV_arch names an extension outside RV64GC"}
                      for name in names if name not in RV64GC_EXTENSIONS]


def audit_object(obj: str, unit: Unit, listing: str, attributes: str) -> dict:
    compressed_allowed = not unit.norvc
    entries = parse_listing(listing)
    offenses = []
    for entry in entries:
        verdict = classify(entry, compressed_allowed)
        if verdict:
            offenses.append({**entry, "kind": verdict[0], "reason": verdict[1]})
    arch, attribute_offenses = audit_attributes(attributes)
    instructions = [entry for entry in entries if entry["encoding"]]
    return {"object": obj, "unit": unit.name,
            "compressed": "allowed" if compressed_allowed else "forbidden", "arch": arch,
            "instruction_count": len(instructions),
            "compressed_count": sum(len(entry["encoding"]) == 4 for entry in instructions),
            "offenses": offenses + attribute_offenses}


# --------------------------------------------------------------------------
# Guest side: runs inside the container under python3 -I -B
# --------------------------------------------------------------------------


def limit_child() -> None:
    """Keep core files and runaway output out of the mounted directory."""
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    hard = resource.getrlimit(resource.RLIMIT_FSIZE)[1]
    limit = FILE_LIMIT if hard == resource.RLIM_INFINITY else min(FILE_LIMIT, hard)
    resource.setrlimit(resource.RLIMIT_FSIZE, (limit, hard))


def execute(step: dict, directory: Path) -> dict:
    row = {"id": step["id"], "exit": None, "signal": None, "status": None,
           "timed_out": False, "missing_tool": False, "seconds": 0.0}
    if shutil.which(step["argv"][0]) is None:
        row["missing_tool"] = True
        return row
    start = time.monotonic()
    with open(directory / step["stdout"], "wb") as stdout, open(directory / step["stderr"], "wb") as stderr:
        try:
            # A new session lets a timeout kill the whole process group, such as cc1 under gcc.
            process = subprocess.Popen(step["argv"], cwd=directory, stdin=subprocess.DEVNULL,
                                       stdout=stdout, stderr=stderr, start_new_session=True,
                                       preexec_fn=limit_child)
        except (OSError, subprocess.SubprocessError) as error:
            stderr.write(f"lane guest: {error}\n".encode())
            row["missing_tool"] = True
            return row
        try:
            code = process.wait(timeout=step["timeout"])
        except subprocess.TimeoutExpired:
            row["timed_out"] = True
            try:
                os.killpg(process.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            code = process.wait()
    row["seconds"] = round(time.monotonic() - start, 3)
    if code < 0:
        row["signal"], row["status"] = -code, 128 - code
    else:
        row["exit"], row["status"] = code, code
    return row


def write_json(path: Path, value: dict) -> None:
    partial = path.with_name(path.name + ".partial")
    partial.write_text(json.dumps(value))
    partial.replace(path)


def guest(plan_path: Path) -> int:
    """Run each case until its first failing step and record every step."""
    raw = plan_path.read_bytes()
    plan = json.loads(raw)
    if plan.get("schema") != PLAN_SCHEMA:
        print(f"lane guest: {plan_path} is not a {PLAN_SCHEMA} plan", file=sys.stderr)
        return 1
    base = plan_path.parent
    results = {"schema": RESULT_SCHEMA, "plan_sha256": sha256_bytes(raw), "complete": False,
               "cases": {}}
    for case in plan["cases"]:
        rows = results["cases"][case["name"]] = []
        for step in case["steps"]:
            row = execute(step, base / case["directory"])
            rows.append(row)
            if not succeeded(row):
                break
        write_json(base / "results.json", results)
    results["complete"] = True
    write_json(base / "results.json", results)
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="lane.py", description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    run_parser = commands.add_parser("run", help="build and run every case of a manifest",
                                     description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    run_parser.add_argument("manifest", type=Path, help="JSON manifest inside the repository")
    run_parser.add_argument("--work", type=Path, help="work directory inside the repository")
    guest_parser = commands.add_parser("guest", help="run a plan inside the container")
    guest_parser.add_argument("plan", type=Path)
    args = parser.parse_args(argv)
    if args.command == "guest":
        return guest(args.plan)
    try:
        return run(args.manifest, args.work, ROOT)
    except ManifestError as error:
        print(f"lane.py: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
