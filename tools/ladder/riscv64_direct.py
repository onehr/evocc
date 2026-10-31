#!/usr/bin/env python3
"""Direct builds of the ladder's subjects for RISC-V64 Linux.

`--target riscv64-unknown-linux-gnu` of the ladder lanes (docs/design/
riscv64-linux.md, Sections 5.7 and 6, M4). The AArch64 rungs build a subject
with the reference compiler and replace the objects that EvoCC can make. Here
CC is EvoCC: the subject's own configure and make run with
`CC="evocc --target=riscv64-unknown-linux-gnu ..."`, EvoCC compiles every unit
the build names, and the subject's own suite judges the result.

Everything runs in one container of evo-riscv64-probe:20261028:

  - EvoCC is the Linux ARM64 build of this repository (target
    aarch64-unknown-linux-musl, linked by rust-lld), so that the compiler runs
    where the build runs and the assembler and the linker are the image's
    cross GCC 14.
  - qemu-riscv64 is the binfmt_misc handler of RISC-V64 ELF files, so that a
    configure probe, a make recipe or a test that starts what it built runs it
    in the emulator and never on the host (tools/ladder/riscv64_root).
  - The image's GCC 14 builds the same subject in the same container as the
    reference. A suite that fails there fails for the environment.

After the suite the lane recompiles every unit that the build log shows, one
`-c` command each, and audits the objects with tools/riscv64/audit.py: the
baseline instruction set, no compressed instruction, and EvoCC as the only
producer. A receipt of tests/contracts/ names the identities, the
denominators and the results; the build and capture directories are deleted
after a pass.
"""

from __future__ import annotations

import dataclasses
import datetime as dt
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]

TARGET = "riscv64-unknown-linux-gnu"
LINUX_TARGET = "aarch64-unknown-linux-musl"
IMAGE = "evo-riscv64-probe:20261028"
IMAGE_DIGEST = "sha256:c9e7d70fb97264c21dd1a3b24657d5fceab0aca88e2a59f92fe876d3f8c09a79"
CONTAINER = "/usr/local/bin/container"
#: The pinned archives that earlier runs fetched; this lane never downloads.
PINNED = ROOT / ".build" / "ladder"
RUNS = ROOT / "target" / "ladder" / TARGET
SYSROOT = ROOT / "sysroot" / TARGET
SYSROOT_CONTRACT = ROOT / "contracts" / f"sysroot-{TARGET}.json"
RECEIPTS = ROOT / "tests" / "contracts"
ISA = ("-march=rv64gc", "-mabi=lp64d")
REFERENCE_CC = "riscv64-linux-gnu-gcc-14 " + " ".join(ISA)
#: What each link mode adds to the command that compiles and links a unit. A
#: unit that is only compiled ignores the link options. Without a mode the
#: driver links what GCC 14 links by default, a dynamic PIE.
LINK_MODES = {"static": "-static", "pie": "-pie", "shared": "-fPIC -pie"}


def command(base: str, args) -> str:
    """`base`, the compiler command of a run, with the link mode of `args`."""
    mode = getattr(args, "link_mode", None)
    return f"{base} {LINK_MODES[mode]}" if mode else base
EVOCC_CC = f"evocc --target={TARGET}"
#: AGENTS.md: start nothing below 25 GiB of free disk.
MIN_FREE_BYTES = 25 * 1024 ** 3
SCHEMA_VERSION = 1

#: Options whose value is the next argument.
VALUED = frozenset({"-I", "-D", "-U", "-include", "-imacros", "-isystem", "-iquote", "-idirafter",
                    "-x", "-MF", "-MT", "-MQ", "-o", "-L", "-l", "-Xlinker", "-T", "-target"})
#: Options of a link or of a dependency file: a compile of one unit leaves them out.
LINK_ONLY = frozenset({"-shared", "-static", "-pie", "-no-pie", "-rdynamic", "-M", "-MM", "-MD",
                       "-MMD", "-MP", "-MG", "-pthread"})
#: A shell variable that a recipe leaves for the shell to expand and that names libraries.
LIBRARY_VARIABLE = re.compile(r"\$\{?[A-Za-z_]*(?:LIBS|LIB_SPEC)\}?")
ENTERING = re.compile(r"^g?make(?:\[\d+\])?: Entering directory '(?P<dir>[^']*)'")
LEAVING = re.compile(r"^g?make(?:\[\d+\])?: Leaving directory '(?P<dir>[^']*)'")


@dataclasses.dataclass(frozen=True)
class Archive:
    """A pinned archive beside the subject's tree: a harness input or a suite."""

    #: The path below .build/ladder/ of the archive that an earlier run fetched.
    path: str
    sha256: str
    #: The directory that the archive unpacks to, which the commands name.
    tree: str
    #: Unpack into the harness directory shared by both builds, not into the tree's.
    harness: bool = False


@dataclasses.dataclass(frozen=True)
class Direct:
    """How to build and test a subject with CC=evocc for RISC-V64 Linux.

    The commands are shell fragments of the subject's own documented build, run
    inside the container with ``CC`` set to the compiler of the run, either EvoCC
    or the reference. The tree is /work/src/<tree>, the harness /work/harness.
    """

    build: str
    test: str
    #: Run once per container, before the build, in /work/src: dependencies
    #: that the reference compiler builds, such as Tcl for SQLite's suite.
    prepare: str = ""
    archives: tuple[Archive, ...] = ()
    #: Shims of tools/ladder/riscv64_root that the container needs.
    shims: tuple[str, ...] = ()
    #: Whether the build links with -static in the compiler command. A build
    #: that links a shared object itself cannot, for the reference compiler too.
    static: bool = True
    cpus: int = 2
    memory: str = "4G"
    timeout: int = 7200
    #: Disclosures of what the reference compiler built, for the receipt.
    harness: tuple[dict, ...] = ()
    notes: tuple[str, ...] = ()
    #: A shell fragment that runs before each recompiled unit, in its directory,
    #: where the recipe leaves variables for the shell to expand.
    audit_prefix: str = ""


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def run(argv: list[str], **kwargs) -> subprocess.CompletedProcess:
    return subprocess.run(argv, capture_output=True, text=True, check=False, **kwargs)


def now() -> str:
    return dt.datetime.now(dt.timezone.utc).strftime("%Y%m%dT%H%M%SZ")


# --------------------------------------------------------------------------
# the host side: space, image, compiler


def require_free_space() -> None:
    free = shutil.disk_usage(ROOT).free
    if free < MIN_FREE_BYTES:
        raise SystemExit(f"free disk {free / 1024 ** 3:.1f} GiB is below 25 GiB; start nothing")


def image_identity() -> dict:
    """The image name and the digest that the runtime reports."""
    done = run([CONTAINER, "image", "inspect", IMAGE])
    if done.returncode != 0:
        raise SystemExit(f"load {IMAGE} first")
    digest = json.loads(done.stdout)[0]["configuration"]["descriptor"]["digest"]
    if digest != IMAGE_DIGEST:
        raise SystemExit(f"{IMAGE} has digest {digest}, not the pinned {IMAGE_DIGEST}")
    return {"name": IMAGE, "digest": digest}


def linker_wrapper() -> Path:
    """A linker for the cross build that needs no Linux toolchain on the host.

    rustc passes the arguments of a cc driver and the musl target brings its own
    start files and C library, so rust-lld in its GNU flavor links the program.
    """
    sysroot = Path(run(["rustc", "--print", "sysroot"]).stdout.strip())
    host = re.search(r"^host: (\S+)", run(["rustc", "-vV"]).stdout, re.MULTILINE)[1]
    lld = sysroot / "lib" / "rustlib" / host / "bin" / "rust-lld"
    if not lld.is_file():
        raise SystemExit(f"rust-lld is missing: {lld}")
    wrapper = ROOT / "target" / "ladder" / f"link-{LINUX_TARGET}.py"
    wrapper.parent.mkdir(parents=True, exist_ok=True)
    wrapper.write_text(
        "#!/usr/bin/env python3\n"
        f"import os, sys\nlld = {str(lld)!r}\nout = ['-flavor', 'gnu', '-m', 'aarch64linux']\n"
        "args, i = sys.argv[1:], 0\n"
        "while i < len(args):\n"
        "    a = args[i]\n"
        "    if a in ('-nostartfiles', '-nodefaultlibs', '-nostdlib', '-no-pie'):\n"
        "        pass\n"
        "    elif a.startswith('-Wl,'):\n"
        "        out += a[4:].split(',')\n"
        "    elif a in ('-L', '-o', '-l'):\n"
        "        out += [a, args[i + 1]]\n"
        "        i += 1\n"
        "    else:\n"
        "        out.append(a)\n"
        "    i += 1\n"
        "os.execv(lld, [lld] + out)\n"
    )
    wrapper.chmod(0o755)
    return wrapper


def build_environment() -> dict[str, str]:
    """The environment of the cross build.

    The lane names the revision of the run, so that the compiler it builds prints
    that revision and a changed revision rebuilds the compiler.
    """
    environment = dict(os.environ)
    environment["CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER"] = str(linker_wrapper())
    git = ["git", "-C", str(ROOT)]
    environment["EVOCC_BUILD_COMMIT"] = run([*git, "rev-parse", "--short=12", "HEAD"]).stdout.strip()
    environment["EVOCC_BUILD_DATE"] = run([*git, "log", "-1", "--format=%cs", "HEAD"]).stdout.strip()
    return environment


def linux_evocc(build: bool = True) -> Path:
    """The Linux ARM64 build of this repository's compiler, built when stale."""
    binary = ROOT / "target" / LINUX_TARGET / "release" / "evocc"
    if build:
        environment = build_environment()
        built = subprocess.run(
            ["cargo", "build", "--release", "--offline", "--target", LINUX_TARGET, "-p", "evocc"],
            cwd=ROOT, env=environment, check=False)
        if built.returncode != 0:
            raise SystemExit("the Linux ARM64 build of the compiler failed")
    if not binary.is_file():
        raise SystemExit(f"build the compiler for {LINUX_TARGET} first: {binary}")
    return binary


def compiler_identity(binary: Path) -> dict:
    commit = run(["git", "-C", str(ROOT), "rev-parse", "HEAD"]).stdout.strip()
    dirty = bool(run(["git", "-C", str(ROOT), "status", "--porcelain", "--untracked-files=no"]).stdout.strip())
    return {"binary": str(binary.relative_to(ROOT)), "sha256": sha256_file(binary),
            "buildTarget": LINUX_TARGET, "repositoryCommit": commit, "dirtyTree": dirty,
            "driver": EVOCC_CC}


def sysroot_identity() -> dict:
    contract = json.loads(SYSROOT_CONTRACT.read_text())
    return {"contract": str(SYSROOT_CONTRACT.relative_to(ROOT)),
            "contractSha256": sha256_file(SYSROOT_CONTRACT),
            "headers": len(contract["files"]), "imageDigest": contract["image_digest"]}


# --------------------------------------------------------------------------
# the container


def container_run(mounts: dict[Path, tuple[str, bool]], script: str, *, cpus: int, memory: str,
                  timeout: int) -> subprocess.CompletedProcess:
    """One shell script in a fresh container; mounts map a host path to (guest path, read only)."""
    argv = [CONTAINER, "run", "--rm", "--platform", "linux/arm64", "--network", "none",
            "--cpus", str(cpus), "--memory", memory, "--cap-add", "CAP_SYS_ADMIN",
            "--progress", "none"]
    for host, (guest, readonly) in mounts.items():
        argv += ["-v", f"{host}:{guest}" + (":ro" if readonly else "")]
    argv += [IMAGE, "sh", script]
    try:
        return run(argv, timeout=timeout)
    except subprocess.TimeoutExpired:
        return subprocess.CompletedProcess(argv, 124, "", f"the container ran longer than {timeout} s")


def base_mounts(evocc: Path) -> dict[Path, tuple[str, bool]]:
    return {
        evocc: ("/opt/evocc/bin/evocc", True),
        SYSROOT: (f"/opt/evocc/sysroot/{TARGET}", True),
        HERE / "riscv64_root": ("/opt/lane", True),
        ROOT / "tools" / "riscv64": ("/opt/lane-tools", True),
        HERE: ("/opt/ladder", True),
    }


def read_status(path: Path) -> dict[str, str]:
    values = {}
    if path.is_file():
        for line in path.read_text().splitlines():
            key, _, value = line.partition("=")
            values[key] = value
    return values


#: The versions of the tools of a run, written beside its status.
VERSIONS = (
    "{ evocc --version | head -1; riscv64-linux-gnu-gcc-14 --version | head -1; "
    "riscv64-linux-gnu-as --version | head -1; qemu-riscv64 --version | head -1; "
    "uname -sm; } > /work/logs/versions.txt 2>&1"
)


def phase_script(direct: Direct, tree: str, cc: str) -> str:
    """The script of one build and test, as the container runs it."""
    steps = [
        "set -u",
        f"LANE_SHIMS='{' '.join(direct.shims)}'",
        "export LANE_SHIMS",
        '. /opt/lane/environment.sh || { echo "environment-status=1" >> /work/logs/status; exit 0; }',
        "export PATH=/opt/evocc/bin:$PATH",
        f"export CC={shlex.quote(cc)}",
        VERSIONS,
        "cd /work/src",
    ]
    if direct.prepare:
        steps += [
            "if [ ! -e /work/harness/.prepared ]; then",
            f"( \n{direct.prepare}\n) > /work/logs/prepare.log 2>&1; s=$?",
            'echo "prepare-status=$s" >> /work/logs/status',
            "[ $s -eq 0 ] && touch /work/harness/.prepared",
            "fi",
        ]
    steps += [
        f"cd /work/src/{tree} || exit 0",
        "t0=$(date +%s)",
        # The trace shows the commands of the fragment itself, such as a loop
        # over the programs of a suite, beside the commands that make prints.
        f"( set -x\n{direct.build}\n) > /work/logs/build.log 2>&1; s=$?",
        'echo "build-status=$s" >> /work/logs/status',
        'echo "build-seconds=$(( $(date +%s) - t0 ))" >> /work/logs/status',
        "if [ $s -eq 0 ]; then",
        "t0=$(date +%s)",
        f"( \n{direct.test}\n) > /work/logs/test.log 2>&1; s=$?",
        'echo "test-status=$s" >> /work/logs/status',
        'echo "test-seconds=$(( $(date +%s) - t0 ))" >> /work/logs/status',
        "fi",
    ]
    return "\n".join(steps) + "\n"


# --------------------------------------------------------------------------
# archives and the build log


def pinned(archive: Archive) -> Path:
    path = PINNED / archive.path
    if not path.is_file():
        raise SystemExit(f"the pinned archive is missing: {path}")
    digest = sha256_file(path)
    if digest != archive.sha256:
        raise SystemExit(f"{path.name}: digest {digest} does not match the pin {archive.sha256}")
    return path


def unpack(path: Path, destination: Path) -> None:
    destination.mkdir(parents=True, exist_ok=True)
    if path.suffix == ".zip":
        done = run(["unzip", "-q", str(path), "-d", str(destination)])
    else:
        done = run(["tar", "-xf", str(path), "-C", str(destination)])
    if done.returncode != 0:
        raise SystemExit(f"cannot unpack {path}: {done.stderr[-500:]}")


def logical_lines(log: str) -> list[str]:
    """The lines of a log, with a line that ends in a backslash joined to the next.

    Make prints a recipe of several lines as written, and SQLite's compile
    command is one of them.
    """
    lines, pending = [], ""
    for line in log.splitlines():
        if line.endswith("\\"):
            pending += line[:-1] + " "
        else:
            lines.append(pending + line)
            pending = ""
    if pending:
        lines.append(pending)
    return lines


def commands_of(log: str) -> list[dict]:
    """The commands of a make log that run EvoCC, with the directory each ran in."""
    stack = [""]
    found = []
    for line in logical_lines(log):
        entering = ENTERING.match(line)
        if entering:
            stack.append(entering["dir"])
            continue
        if LEAVING.match(line):
            if len(stack) > 1:
                stack.pop()
            continue
        if "evocc" not in line:
            continue
        lexer = shlex.shlex(line.strip(), posix=True, punctuation_chars=";")
        lexer.whitespace_split = True
        lexer.commenters = ""
        try:
            tokens = list(lexer)
        except ValueError:
            continue
        current: list[str] = []
        pieces = []
        for token in tokens:
            if token in ("&&", "||", ";", "|"):
                pieces.append(current)
                current = []
            else:
                current.append(token)
        pieces.append(current)
        for piece in pieces:
            # The trace of a shell prefixes a command with one or more plus signs.
            while piece and (set(piece[0]) == {"+"} or ("=" in piece[0] and not piece[0].startswith("-"))):
                piece = piece[1:]
            if piece and os.path.basename(piece[0]) == "evocc":
                found.append({"directory": stack[-1], "argv": piece})
    return found


def unit_commands(commands: list[dict], tree: str) -> list[dict]:
    """One `-c` command for each C source of each EvoCC command.

    The command keeps its options, and drops what only a link or a dependency
    file needs. The object goes to its own name, so that building the units
    leaves the tree alone.
    """
    units = []
    for command in commands:
        argv = command["argv"]
        sources, flags, index = [], [argv[0]], 1
        while index < len(argv):
            token = argv[index]
            if token in VALUED:
                if token not in ("-o", "-MF", "-MT", "-MQ", "-L", "-l", "-Xlinker"):
                    flags += argv[index:index + 2]
                index += 2
                continue
            if (token == "-c" or token in LINK_ONLY or token.startswith(("-l", "-L", "-Wl,"))
                    or LIBRARY_VARIABLE.fullmatch(token)):
                index += 1
                continue
            if token.endswith(".c") and not token.startswith("-"):
                sources.append(token)
            elif token.endswith((".o", ".a", ".so")) and not token.startswith("-"):
                pass
            else:
                flags.append(token)
            index += 1
        built = None
        if "-c" in argv and "-o" in argv and len(sources) == 1:
            built = argv[argv.index("-o") + 1]
        for source in sources:
            units.append({"directory": command["directory"], "source": source, "flags": flags,
                          "built": built})
    return units


# --------------------------------------------------------------------------
# a subject


def tail(text: str, limit: int = 1500) -> str:
    return text[-limit:]


def read_log(path: Path) -> str:
    return path.read_text(errors="replace") if path.is_file() else ""


UNITY = re.compile(r"(\d+) Tests (\d+) Failures (\d+) Ignored")
MARKERS = ("final OK", "zlib test OK", "zlib 64-bit test OK")


def suite_summary(log: str) -> dict:
    """What the log of a suite counts: the programs and tests it names, and its verdict markers."""
    summary: dict = {}
    unity = UNITY.findall(log)
    if unity:
        summary["unityPrograms"] = len(unity)
        summary["unityTests"] = sum(int(tests) for tests, _, _ in unity)
        summary["unityFailures"] = sum(int(failures) for _, failures, _ in unity)
        summary["unityIgnored"] = sum(int(ignored) for _, _, ignored in unity)
    for line in reversed(log.splitlines()):
        if line.startswith("{") and line.endswith("}"):
            try:
                summary["verdict"] = json.loads(line)
            except ValueError:
                continue
            break
    found = [marker for marker in MARKERS if marker in log]
    if found:
        summary["markers"] = found
    return summary


def log_digests(directory: Path) -> dict:
    """The SHA-256 of each log of a phase, which the receipt keeps instead of the log."""
    return {path.name: sha256_file(path) for path in sorted(directory.glob("*.log"))}


def shell_word(token: str) -> str:
    """A token as shell text: a variable the recipe left stays a variable."""
    return token if re.fullmatch(r"\$\{?[A-Za-z_][A-Za-z_0-9]*\}?", token) else shlex.quote(token)


def audit_commands(run_dir: Path, evocc: Path, sources: str, units: list[dict], tree: str,
                   prefix: str = "") -> dict:
    """Recompile each unit, alone and with its own options, and audit the objects.

    The build leaves the tree as it is. `sources` names the directory of the
    run that holds the tree the build made, and `tree` the tree in it.
    """
    audit_dir = run_dir / "audit"
    audit_dir.mkdir(exist_ok=True)
    jobs = []
    for number, unit in enumerate(units):
        object_path = f"/work/audit/{number:04d}.o"
        directory = unit["directory"] or f"/work/src/{tree}"
        built = unit.get("built")
        argv = [*unit["flags"], "-c", unit["source"], "-o", object_path]
        job = {"cwd": directory, "source": unit["source"], "object": object_path,
               "compare": os.path.normpath(os.path.join(directory, built)) if built else None,
               "argv": argv}
        if prefix:
            job["shell"] = f"{prefix}; {' '.join(shell_word(token) for token in argv)}"
        jobs.append(job)
    (audit_dir / "commands.json").write_text(json.dumps(jobs))
    (audit_dir / "audit.sh").write_text(
        "set -u\nLANE_SHIMS=''\nexport LANE_SHIMS\n. /opt/lane/environment.sh || exit 1\n"
        "export PATH=/opt/evocc/bin:$PATH\n"
        "python3 -I -B /opt/lane-tools/audit.py units /work/audit/commands.json "
        "--out /work/audit/report.json 2> /work/audit/summary.txt\n"
        'echo "audit-status=$?" > /work/audit/status\n')
    mounts = base_mounts(evocc)
    mounts[run_dir / sources] = ("/work/src", False)
    mounts[audit_dir] = ("/work/audit", False)
    if (run_dir / "harness").is_dir():
        mounts[run_dir / "harness"] = ("/work/harness", True)
    done = container_run(mounts, "/work/audit/audit.sh", cpus=2, memory="4G", timeout=3600)
    report_path = audit_dir / "report.json"
    report = json.loads(report_path.read_text()) if report_path.is_file() else {}
    summary = audit_dir / "summary.txt"
    return {"units": len(units), "status": read_status(audit_dir / "status").get("audit-status"),
            "totals": report.get("totals"), "failedCommands": report.get("failed_commands", []),
            "tail": tail(summary.read_text() if summary.is_file() else done.stderr)}


def measure(subject, args) -> dict:
    """One complete direct measurement of a subject, from the pinned archive to the receipt."""
    direct: Direct = subject.direct
    if getattr(args, "link_mode", None) == "shared":
        raise SystemExit(f"{subject.name} has no shared-object form; only ctest runs as shared objects")
    if getattr(args, "link_mode", None) == "static" and not direct.static:
        raise SystemExit(f"{subject.name} links shared objects in its own build, which -static refuses")
    require_free_space()
    image = image_identity()
    run_id = args.run_id or now()
    run_dir = RUNS / subject.name / run_id
    if run_dir.exists():
        raise SystemExit(f"{run_dir} exists")
    evocc = Path(args.linux_evocc) if getattr(args, "linux_evocc", None) else linux_evocc()
    primary = PINNED / subject.name / subject.url.rsplit("/", 1)[-1]
    archives = [Archive(f"{subject.name}/{primary.name}", subject.sha256, subject.tree), *direct.archives]
    sources = {}
    for archive in archives:
        if archive.harness:
            unpack(pinned(archive), run_dir / "harness")
    (run_dir / "harness").mkdir(parents=True, exist_ok=True)
    for mode in ("evocc", "reference"):
        tree_root = run_dir / f"src-{mode}"
        for archive in archives:
            if not archive.harness:
                unpack(pinned(archive), tree_root)
        (run_dir / f"logs-{mode}").mkdir(parents=True, exist_ok=True)
        sources[mode] = tree_root
    results = {}
    modes = ("evocc",) if getattr(args, "no_reference", False) else ("reference", "evocc")
    for mode in modes:
        compiler = command(EVOCC_CC if mode == "evocc" else REFERENCE_CC, args)
        mounts = base_mounts(evocc)
        mounts[sources[mode]] = ("/work/src", False)
        mounts[run_dir / "harness"] = ("/work/harness", False)
        mounts[run_dir / f"logs-{mode}"] = ("/work/logs", False)
        script = run_dir / f"logs-{mode}" / "run.sh"
        script.write_text(phase_script(direct, subject.tree, compiler))
        started = time.monotonic()
        done = container_run(mounts, "/work/logs/run.sh", cpus=direct.cpus, memory=direct.memory,
                             timeout=direct.timeout)
        status = read_status(run_dir / f"logs-{mode}" / "status")
        results[mode] = {
            "compiler": compiler, "status": status, "seconds": round(time.monotonic() - started),
            "tools": read_log(run_dir / f"logs-{mode}" / "versions.txt").splitlines(),
            "passed": status.get("build-status") == "0" and status.get("test-status") == "0",
            "logSha256": log_digests(run_dir / f"logs-{mode}"),
            "suite": suite_summary(read_log(run_dir / f"logs-{mode}" / "test.log")),
            "buildTail": tail(read_log(run_dir / f"logs-{mode}" / "build.log")),
            "testTail": tail(read_log(run_dir / f"logs-{mode}" / "test.log")),
            "containerStderr": tail(done.stderr, 600),
        }
        print(f"{subject.name} {mode}: {status}", flush=True)
    receipt = receipt_of(subject, direct, run_id, image, evocc, results, run_dir)
    receipt["linkMode"] = getattr(args, "link_mode", None)
    return finish(subject, receipt, run_dir, results.get("evocc", {}).get("passed", False), args)


def receipt_of(subject, direct: Direct, run_id: str, image: dict, evocc: Path, results: dict,
               run_dir: Path) -> dict:
    evocc_log = read_log(run_dir / "logs-evocc" / "build.log")
    commands = commands_of(evocc_log)
    units = unit_commands(commands, subject.tree)
    audit = None
    if results.get("evocc", {}).get("passed"):
        audit = audit_commands(run_dir, evocc, "src-evocc", units, subject.tree, direct.audit_prefix)
    return {
        "schemaVersion": SCHEMA_VERSION,
        "rung": "M4",
        "subject": subject.name,
        "authority": "docs/design/riscv64-linux.md, Sections 5.7 and 6 (M4)",
        "run": run_id,
        "target": TARGET,
        "pin": subject.pin,
        "url": subject.url,
        "tarballSha256": subject.sha256,
        "compiler": compiler_identity(evocc),
        "environment": {"image": image, "sysroot": sysroot_identity(),
                        "containerFlags": ["--platform", "linux/arm64", "--network none",
                                           f"--cpus {direct.cpus}", f"--memory {direct.memory}",
                                           "--cap-add CAP_SYS_ADMIN"],
                        "root": "tools/ladder/riscv64_root/environment.sh",
                        "shims": list(direct.shims)},
        "commands": {"prepare": direct.prepare, "build": direct.build, "test": direct.test},
        "units": {"compileCommands": len(commands), "sources": len(units),
                  "files": sorted({unit["source"] for unit in units})},
        "audit": audit,
        "reference": results.get("reference"),
        "evocc": results.get("evocc"),
        "harness": list(direct.harness),
        "notes": list(direct.notes),
    }


def finish(subject, receipt: dict, run_dir: Path, passed: bool, args) -> dict:
    audit = receipt["audit"] or {}
    totals = audit.get("totals") or {}
    clean = bool(passed and totals and totals.get("offenses") == 0
                 and totals.get("failed_commands") == 0
                 and set(totals.get("producers", {})) == {"evocc"})
    reference = receipt.get("reference")
    receipt["passed"] = clean and (reference is None or reference["passed"])
    receipt["summaryLine"] = (
        f"{subject.name}: {receipt['units']['sources']} units by EvoCC in a "
        f"{'passing' if passed else 'failing'} direct build for {TARGET}; "
        f"{totals.get('objects', 0)} objects audited, {totals.get('offenses', 'no')} offenses")
    (run_dir / "receipt.json").write_text(json.dumps(receipt, indent=1) + "\n")
    link_mode = f"-{receipt['linkMode']}" if receipt.get("linkMode") else ""
    stem = f"riscv64-ladder-{subject.name}{link_mode}-{receipt['run'][:8]}"
    path = RECEIPTS / f"{stem}-receipt.json"
    if args.write_receipt and receipt["passed"]:
        number = 1
        while path.exists():
            number += 1
            path = path.with_name(f"{stem}-{number}-receipt.json")
        path.write_text(json.dumps(receipt, indent=1) + "\n")
        print("receipt:", path.relative_to(ROOT))
    print(receipt["summaryLine"])
    if receipt["passed"] and not args.keep:
        shutil.rmtree(run_dir, ignore_errors=True)
    elif not receipt["passed"]:
        print(f"kept {run_dir}")
    return receipt


# --------------------------------------------------------------------------
# c-testsuite


CTEST_COMMIT = "5c7275656d75"
CTEST_URL = "https://github.com/c-testsuite/c-testsuite.git"
#: Each program is compiled, linked and run alone; a program passes when it
#: exits 0 and its standard output equals the .expected file. These are the
#: rules of the AArch64 rung (tools/ladder/e0.py) and of the suite's posix runner.
CTEST_SCRIPT = r"""
set -u
LANE_SHIMS=''
export LANE_SHIMS
. /opt/lane/environment.sh || { echo "environment-status=1" >> /work/logs/status; exit 0; }
export PATH=/opt/evocc/bin:$PATH
CC=%(cc)s
%(versions)s
mkdir -p /work/bin
%(launcher)s
cd /work/src
for c in *.c; do
    b=${c%%.c}
    if ! timeout 300 $CC $c -o /work/bin/$b%(suffix)s -lm > /work/logs/$b.cc 2>&1; then
        echo "$b compile-fail" >> /work/logs/results
        continue
    fi
    timeout 60 %(launch)s/work/bin/$b%(suffix)s > /work/logs/$b.out 2> /work/logs/$b.err
    rc=$?
    if [ $rc -eq 0 ] && cmp -s /work/logs/$b.out $c.expected; then
        echo "$b pass $(wc -c < /work/logs/$b.err)" >> /work/logs/results
    else
        echo "$b fail rc=$rc" >> /work/logs/results
    fi
done
echo "test-status=0" >> /work/logs/status
"""


#: In the shared mode each program is a shared object that exports `main`, and
#: a launcher that the reference compiler builds loads it and calls `main`.
LAUNCHER = r"""
cat > /work/bin/launcher.c <<'SOURCE'
#include <dlfcn.h>
#include <stdio.h>
int main(int argc, char **argv)
{
    void *object = dlopen(argv[1], RTLD_NOW);
    int (*entry)(int, char **) = object ? (int (*)(int, char **))dlsym(object, "main") : 0;
    if (!entry) {
        fprintf(stderr, "launcher: %%s\n", dlerror());
        return 125;
    }
    return entry(argc - 1, argv + 1);
}
SOURCE
riscv64-linux-gnu-gcc-14 -O2 /work/bin/launcher.c -o /work/bin/launcher -ldl || echo "launcher-status=1" >> /work/logs/status
"""


@dataclasses.dataclass(frozen=True)
class Ctest:
    """The subject record of c-testsuite, for the receipt."""

    name: str = "ctest"
    pin: str = f"c-testsuite {CTEST_COMMIT}, tests/single-exec"
    url: str = CTEST_URL
    sha256: str = ""
    tree: str = "single-exec"


def ctest(args) -> dict:
    """c-testsuite for RISC-V64: every program compiled by EvoCC and run under QEMU."""
    require_free_space()
    image = image_identity()
    source = PINNED / "ctest"
    head = run(["git", "-C", str(source), "rev-parse", "HEAD"]).stdout.strip()
    if not head.startswith(CTEST_COMMIT):
        raise SystemExit(f"c-testsuite is at {head}, not {CTEST_COMMIT}")
    programs = sorted((source / "tests" / "single-exec").glob("*.c"))
    run_id = args.run_id or now()
    run_dir = RUNS / "ctest" / run_id
    if run_dir.exists():
        raise SystemExit(f"{run_dir} exists")
    evocc = Path(args.linux_evocc) if getattr(args, "linux_evocc", None) else linux_evocc()
    modes = ("evocc",) if getattr(args, "no_reference", False) else ("reference", "evocc")
    results = {}
    for mode in modes:
        base = EVOCC_CC if mode == "evocc" else REFERENCE_CC
        shared = getattr(args, "link_mode", None) == "shared"
        compiler = f"{base} -fPIC -shared" if shared else command(base, args)
        sources = run_dir / f"src-{mode}"
        logs = run_dir / f"logs-{mode}"
        sources.mkdir(parents=True)
        logs.mkdir()
        for path in programs:
            shutil.copyfile(path, sources / path.name)
            expected = path.with_name(path.name + ".expected")
            shutil.copyfile(expected, sources / expected.name)
        script = logs / "run.sh"
        script.write_text(
            CTEST_SCRIPT
            % {
                "cc": shlex.quote(compiler),
                "versions": VERSIONS,
                "launcher": LAUNCHER if shared else "",
                "suffix": ".so" if shared else "",
                "launch": "/work/bin/launcher " if shared else "",
            }
        )
        mounts = base_mounts(evocc)
        mounts[sources] = ("/work/src", False)
        mounts[logs] = ("/work/logs", False)
        started = time.monotonic()
        done = container_run(mounts, "/work/logs/run.sh", cpus=2, memory="4G", timeout=7200)
        rows = {}
        for line in read_log(logs / "results").splitlines():
            name, _, verdict = line.partition(" ")
            rows[name] = verdict
        passed = sorted(name for name, verdict in rows.items() if verdict.startswith("pass"))
        failures = {name: verdict for name, verdict in rows.items() if not verdict.startswith("pass")}
        silent = sum(1 for name in passed if rows[name].endswith(" 0"))
        results[mode] = {
            "compiler": compiler, "status": read_status(logs / "status"),
            "tools": read_log(logs / "versions.txt").splitlines(),
            "seconds": round(time.monotonic() - started),
            "programs": len(programs), "passed": len(passed) == len(programs) and not failures,
            "passCount": len(passed), "failures": failures,
            "passingProgramsWithEmptyStderr": silent,
            "containerStderr": tail(done.stderr, 600),
        }
        print(f"ctest {mode}: {len(passed)} of {len(programs)} pass", flush=True)
    subject = Ctest()
    # One compile command for each program, as the run made them.
    units = [{"directory": "/work/src", "source": path.name, "flags": EVOCC_CC.split()}
             for path in programs]
    audit = audit_commands(run_dir, evocc, "src-evocc", units, "") if results["evocc"]["passed"] else None
    receipt = {
        "schemaVersion": SCHEMA_VERSION, "rung": "M4", "subject": "ctest",
        "authority": "docs/design/riscv64-linux.md, Sections 5.7 and 6 (M4)",
        "run": run_id, "target": TARGET, "pin": subject.pin, "url": subject.url,
        "sourceCommit": head, "compiler": compiler_identity(evocc),
        "environment": {"image": image, "sysroot": sysroot_identity(),
                        "containerFlags": ["--platform", "linux/arm64", "--network none",
                                           "--cpus 2", "--memory 4G", "--cap-add CAP_SYS_ADMIN"],
                        "root": "tools/ladder/riscv64_root/environment.sh", "shims": []},
        "commands": {"build": "$CC $program.c -o $program -lm",
                     "test": "timeout 60 ./$program; exit 0 and stdout equal to $program.c.expected"},
        "units": {"compileCommands": len(programs), "sources": len(programs),
                  "files": [path.name for path in programs]},
        "audit": audit, "reference": results.get("reference"), "evocc": results["evocc"],
        "harness": [], "notes": [
            "The programs, their expected output and the pass rule are those of the AArch64 rung "
            "(tools/ladder/e0.py); the linked program is dynamic and PIE, as the compiler driver makes it.",
            "The suite's posix runner compares standard output and standard error together; "
            "passingProgramsWithEmptyStderr counts the programs for which that is the same."],
    }
    receipt["linkMode"] = getattr(args, "link_mode", None)
    return finish(subject, receipt, run_dir, results["evocc"]["passed"], args)


def add_arguments(parser) -> None:
    parser.add_argument("--target", default="aarch64-unknown-linux-gnu",
                        choices=("aarch64-unknown-linux-gnu", TARGET))
    parser.add_argument("--linux-evocc", help="the Linux ARM64 build of the compiler (RISC-V64 only)")
    parser.add_argument("--no-reference", action="store_true",
                        help="skip the build and the suite of the reference compiler (RISC-V64 only)")
    parser.add_argument("--link-mode", choices=sorted(LINK_MODES),
                        help="link every program of both builds static or as a PIE; shared makes each "
                        "c-testsuite program a shared object that a launcher loads (RISC-V64 only); "
                        "the default is the driver's own PIE")
    parser.add_argument("--keep", action="store_true",
                        help="keep the run directory after a pass (RISC-V64 only)")
    parser.add_argument("--no-receipt", dest="write_receipt", action="store_false",
                        help="do not write a receipt under tests/contracts/ (RISC-V64 only)")
