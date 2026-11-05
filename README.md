<p align="center">
  <img src="docs/images/logo.png" alt="EvoCC logo: the chameleon mascot with a wrench, in a blue ring. Around the ring are Agents at the top, Lean 4 on the left, EqSat on the right and Rust at the bottom." width="420">
</p>

<h1 align="center">EvoCC</h1>

<p align="center">
  <b>An experimental C compiler, written by AI agents.</b><br>
  Agents propose. Checkers decide.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/compiler-Rust-b7410e" alt="Compiler written in Rust">
  <img src="https://img.shields.io/badge/proofs-Lean%204-0f6cbd" alt="Proofs in Lean 4">
  <img src="https://img.shields.io/badge/target-AArch64%20%7C%20x86--64%20%7C%20RISC--V64-555555" alt="Targets: AArch64 Linux and macOS, x86-64 Linux and RISC-V64 Linux">
  <a href="https://github.com/onehr/evocc/releases"><img src="https://img.shields.io/github/v/release/onehr/evocc?label=release" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="Apache-2.0 license"></a>
</p>

EvoCC is an experimental C compiler for AArch64 Linux and macOS, x86-64 Linux and RISC-V64 Linux.
AI agents wrote it from scratch
in Rust and Lean 4, in under three months, under the direction of one engineer: about 2,400
commits, 350,000 lines of Rust and 69,000 lines of Lean by release 0.1.0. It has its own
preprocessor, parser, three intermediate representations, optimizer, register allocator and
assembly emitter. On AArch64 Linux it builds a Linux kernel that boots, SQLite, Doom and other real
C programs. On x86-64 and RISC-V64 Linux it builds userspace programs such as SQLite, Lua and toybox.

One rule runs through the whole compiler: an untrusted part proposes, and a small checker
decides.

The same checks serve your programs. EvoCC's typed IRs keep each rule of C as an explicit check,
so `evo check` names the exact operation that breaks one, also when GCC's warnings and UBSan miss
it ([undefined behavior](book/src/undefined-behavior.md)). Use `evocc` in place of `cc`, and give
`evo mcp` to your coding agent.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/highlights-dark.svg">
    <img src="docs/images/readme/highlights.svg" alt="Four terminal sessions. evocc builds zlib, and zlib passes its tests. evo check finds a signed overflow in a binary search. GCC 14 with UBSan gives no report and the program returns a wrong value, but evo check finds the uninitialized read. evo prove checks the compilation of abs, and the checked assembly traps on overflow." width="860">
  </picture>
</p>

## Why EvoCC

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/propose-check-dark.svg">
    <img src="docs/images/readme/propose-check-light.svg" alt="At each level of EvoCC, an untrusted part proposes and a small checker decides. AI agents write the code of the compiler; tests and oracles decide: a failing test first, and two interpreters that must agree with GCC 14 and Clang. The EqSat optimizer proposes each rewrite; evocc-checker replays each rewrite against rules that Lean 4 proves for every bit width. For core-v1 functions, each compiler stage proposes its output; five Lean 4 checkers compare the input and output of each stage, and one theorem covers the whole chain. When a check fails, nothing is accepted." width="860">
  </picture>
</p>

- AI agents wrote the compiler. [The paper](docs/paper.md#8-how-agents-built-evocc) tells how one
  engineer directed them, what they got wrong and which checks caught it.
- The IRs keep the rules of C. C-HIR keeps C's types, which bytes are initialized and which object
  each pointer may point to. EvoIR is typed SSA: each rule of C is a predicate and an obligation
  that no pass may delete, and memory and I/O travel on explicit tokens.
- Lean 4 proves each rewrite rule of the EqSat optimizer (`-Oeq-scalar`) for every bit width. For
  the `core-v1` subset on AArch64 Linux, `evo prove` has Lean 4 check each stage, from typed Core
  source to the final assembly text ([checked optimization](book/src/optimization.md),
  [compiling with proof](book/src/proof.md)).
- In registered experiments, agents needed fewer steps or tokens with EvoCC on the bugs that GCC's
  warnings and UBSan miss ([Built for agents](#built-for-agents)).

### One line through the typed IRs

Line 7 of [`mean.c`](examples/mean.c) at four stages of the release compiler:

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/stages-dark.svg">
    <img src="docs/images/readme/stages-light.svg" alt="One line of mean.c, s->count += 1;, at four stages of the release compiler. C-HIR, typed C: s->count is an int of 4 bytes, its bytes are not initialized, and s points into the struct stats object of mean(). EvoIR, typed SSA: the block passes the values ptr<generic>, mem<all> and world, and the line becomes access_in_bounds, a load of bits<32>, signed_add_defined with ub.assume.signed_overflow, add.bits<32> and a store; evo check executes this IR and stops here with E3001 read-of-uninitialized-object at mean.c:7:9; each rule of C is a predicate and an obligation that no pass may delete, and Lean proves the rewrite rules on bits<N> values for every N. AArch64, bits only: movz, ldr, adds, b.vs and str, with no type, no init state and no pointer object; the overflow rule stays a trap, because b.vs leads to brk #3004." width="860">
  </picture>
</p>

## Proven on real code

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/scoreboard-dark.svg">
    <img src="docs/images/readme/scoreboard-light.svg" alt="Results of the release campaign: 2,799 of 2,799 Linux kernel C files compiled by EvoCC, a kernel that boots under HVF and under TCG, and 125 of 125 selected selftests that pass; 0 errors in 329,803 SQLite tests; 0 compiler failures in 15 application lanes and Doom; 220 of 220 c-testsuite programs; 0 Csmith mismatches, with 932 of 1,000 programs that agree and 68 that have no usable reference; 62 rewrite rules proved in Lean 4." width="860">
  </picture>
</p>

These results are for AArch64 Linux. The 0.2.0 compiler measured 12 of the 15 application lanes on
2026-11-04 and Doom on 2026-11-05. The compiler of commit `8177cff2` measured the kernel, Csmith, the
GCC torture tests and the LLVM test suite on 2026-10-27. Records:
[Linux kernel](tests/contracts/kernel-direct-virt-receipt.json),
[SQLite test log](docs/images/showcase/captures.json),
[application lanes, Doom and c-testsuite](tests/contracts/bench-receipt.json),
[Csmith](tests/contracts/ladder-csmith-receipt.json) and
[Lean 4 rules](tests/contracts/lean-p0-receipt.json). The [status page](docs/status.md) and the
[evidence](docs/evidence.md) give each count with its limits.

### On each target

| Subject | AArch64 Linux | x86-64 Linux | RISC-V64 Linux |
| --- | --- | --- | --- |
| Linux kernel | builds and boots | no kernel build | no kernel build |
| c-testsuite | 220 of 220 | 220 of 220 | 220 of 220 |
| SQLite, Lua, zlib, cJSON | tests pass | tests pass | tests pass |
| toybox | same results as GCC | same results as GCC | same results as GCC |
| Zstandard | tests pass | tests pass with `-DDYNAMIC_BMI2=0` | tests pass |
| jq | tests pass, 69 of 70 files by EvoCC | 8 of 9 test scripts | 8 of 9 test scripts |
| Csmith | 0 mismatches in 1,000 programs | 0 mismatches in 800 programs | not run |
| Mbed TLS, TinyCC, musl, PolyBench, Doom | 0 EvoCC failures | not run | not run |

jq's vendored `decNumber.c` overflows `int` in one of its tests, and EvoCC traps on that undefined
behavior. With `-fwrapv` on that file, all 9 scripts pass on x86-64 and RISC-V64. On AArch64, GCC
compiles that file. Records for x86-64 and RISC-V64: the `x86_64-ladder-*` and `riscv64-ladder-*`
files in [`tests/contracts/`](tests/contracts/), and the
[toybox, jq, Zstandard and kernel measurements](tests/contracts/userspace-probe-20261105.json).

## Built for agents

An agent repairs C in a loop: build, run, read, edit. It can act only on what the tools report. In
18 programs of our experiments, GCC 14's warnings and UBSan reported nothing for an uninitialized
read, a dangling pointer or an out-of-bounds access. `evo check` reports each of them with a stable
code and the line, in a JSON record.

### What the agent sees

In this program, `prepare()` keeps a pointer to its local array, and `byte_at()` reads through it
after `prepare()` returns. GCC 14 with `-O0 -Wall -Wextra -fsanitize=undefined` gave the agent this
record. The fixed program gives the same record, byte for byte:

```text
=== build exit 0
=== run exit 16
--- stdout
--- stderr
```

EvoCC's record adds the JSON result of `evo check`. Its `rendered` field, with the path shortened:

```text
error[E3010]: dangling-pointer-access
  --> input.c:43:12
   |
43 |     return view->data[index];
   |            ^^^^^^^^^^^^^^^^^ dangling-pointer-access
   |
   = note: this operation failed on the executed path
```

On the six dangling-pointer programs, Qwen3.8 27B repaired 3 of 18 trials with the GCC record and
18 of 18 with the EvoCC record.

### What an agent gets

- A stable code for each finding, such as `E3010`, and the line. `evo explain E3010` gives the
  rule, with examples that a test runs against the compiler.
- One exit-status rule for each of `evo run`, `check`, `explain`, `fix`, `prove` and `build`. With
  `--json`, each writes one JSON object per line.
- Repairs as data. `evo fix --plan` lists repairs and edits nothing. `evo fix --apply` applies only
  safe repairs; a review repair needs a human.
- The same records for the same input. A test runs `run`, `check`, `explain`, `fix --plan` and
  `prove` twice on fixed inputs and compares the JSON, apart from temporary paths.
- `evo mcp`, which serves `run`, `check`, `explain`, `prove` and `fix_plan`
  ([setup](#give-it-to-your-agent)). [`AGENTS.md`](AGENTS.md), also as [`llms.txt`](llms.txt), and
  the [EvoCC skill](skills/evocc/SKILL.md) give the commands, the exit codes and the review rule.

### What we measured

We gave agents the same bugs with GCC and UBSan or with EvoCC, and registered the predictions
before each measured run.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/agent-results-dark.svg">
    <img src="docs/images/readme/agent-results-light.svg" alt="The same bugs, with GCC 14's warnings and UBSan or with EvoCC: the effort with EvoCC as a share of the effort with GCC and UBSan, and the share of runs that repaired the bug. Silent bugs: GCC 14's warnings and UBSan report nothing. Kimi K3, coding agent, 18 short programs: 325 to 206 steps (−37%), repaired 33 to 36 of 36. Kimi K3, coding agent, 12 programs of 722 lines: 241 to 156 steps (−35%), repaired 24 of 24 with both. Qwen3.8 27B, chat model, 18 short programs: 2,717 to 1,103 tokens (−59%), repaired 30 to 54 of 54. DeepSeek V4.1 Flash, chat model, 18 short programs: 6,421 to 1,534 tokens (−76%), repaired 50 to 54 of 54. MiniMax M3.1 Flash, chat model, 18 short programs: 1,108 to 932 tokens (−16%), repaired 54 of 54 with both. Control bugs: GCC and UBSan report them. Kimi K3, coding agent, 6 programs: 63 to 60 steps (−5%), repaired 11 of 12 with both. Qwen3.8 27B, chat model, 6 programs: 959 to 886 tokens (−8%), repaired 18 of 18 with both. DeepSeek V4.1 Flash, chat model, 6 programs: 979 to 746 tokens (−24%), repaired 18 to 17 of 18. MiniMax M3.1 Flash, chat model, 6 programs: 701 to 770 tokens (+10%), repaired 15 to 16 of 18. Kimi K3: total agent steps over 2 runs of each program. Chat models: mean output tokens per answer over 3 runs. Each saving on silent bugs is a registered prediction that held, with p < 0.01. Mistral Small 4 stopped after 6 of 144 runs and is not shown." width="830">
  </picture>
</p>

- Kimi K3, 144 sessions: p < 0.001 for each step saving and for 40% fewer tokens on short programs.
- Three chat models, 432 trials of one answer: p < 0.01 for each token saving.
- Repairs: more with EvoCC for Qwen3.8 27B, p = 0.004. The others repaired nearly all with both.
- Control bugs, which GCC and UBSan report: about the same repairs with both.

Not every experiment separated the toolchains:

| # | Model and programs | Result |
|---|---|---|
| 1 | DeepSeek V4.1 Flash, as a chat model; 30 short programs | no difference: 91 to 98% repaired on the first try with each toolchain, a ceiling |
| 2 | DeepSeek V4.1 Flash and Qwen3.5 9B; 30 longer programs | inconclusive: most answers ran out of output tokens or time, and the spending limit stopped the run |
| 3 | Kimi K3, as a coding agent; pilots | without a sandbox, the agent downloaded the original sources; with one, a ceiling again |
| 4 | Kimi K3, sandboxed; 18 silent bugs, 6 controls | the same repairs, 23 of 24 with each toolchain; fewer steps with EvoCC, found after the run |
| 5 | Kimi K3, registered replication; 18 short and 12 longer programs | fewer steps and fewer tokens with EvoCC, p < 0.001 |
| 8 | DeepSeek V4.1 Flash, MiniMax M3.1 Flash and Qwen3.8 27B, as chat models; the bugs of 4 | fewer tokens with EvoCC for all three, p < 0.01; more repairs with Qwen3.8 27B, 54 against 30 of 54 |

Protocols 6 and 7 have pilots only. [Agent experiments](book/src/evaluation-agents.md) gives each
protocol, receipt and transcript, and the commands that reproduce each analysis without a model
call.

## Quick start

### Install

Build 0.2.0 from source. You need Git, [Rust](https://rustup.rs) and 25 GiB of free disk space:

```sh
git clone --branch v0.2.0 https://github.com/onehr/evocc.git
cd evocc
cargo build --release --offline --locked -p evocc -p evocc-proofcheck
export PATH="$PWD/target/release:$PATH"
```

This gives `evo` (the commands), `evocc` (the compiler) and `evocc-checker` (the certificate
checker). `evo prove` also needs `evoir-sem` (the Lean checker). [Installation](book/src/install.md)
shows its build and the headers of each target. We build and test EvoCC on macOS on Apple silicon
and on AArch64 Linux. Version 0.1.0 has
[prebuilt archives](https://github.com/onehr/evocc/releases/tag/v0.1.0) for these two hosts; it
compiles for AArch64 only.

The example programs below are in [`examples/`](examples/).

### Compile, as with `cc`

```console
$ evocc hello.c -o hello && ./hello
Hello, world!
$ make CC=evocc
```

### Compile for x86-64 or RISC-V64

Each target needs its Linux headers and a GCC for that target, which assembles and links:

```console
$ evocc --target=x86_64-unknown-linux-gnu --sysroot=DIR --assembler=GCC --linker=GCC hello.c -o hello
$ evocc --target=riscv64-unknown-linux-gnu --sysroot=DIR hello.c -o hello
```

`DIR` holds the headers in `usr/include`, and `GCC` is a GCC for x86-64 Linux. On Linux, the RISC-V64
command finds `riscv64-linux-gnu-gcc` itself. `qemu-riscv64 -L /usr/riscv64-linux-gnu ./hello` runs
the RISC-V64 program on another machine. [Installation](book/src/install.md) shows where the headers
come from.

### Find a famous bug

[`first_bad.c`](examples/first_bad.c) has the binary-search bug that broke Java's
`Arrays.binarySearch` in 2006:

```c
int mid = (lo + hi) / 2;
```

GCC 14 and Apple Clang compile it with `-O2 -Wall -Wextra` and give no warning. The GCC program
does not finish. The Clang program stops with a trap. `evo check` shows the cause:

```console
$ evo check first_bad.c
error[E3004]: signed-integer-overflow
  --> first_bad.c:9:19
   |
 9 |         int mid = (lo + hi) / 2;
   |                   ^^^^^^^^^ signed-integer-overflow
   |
   = note: this operation failed on the executed path
```

Change the line to `int mid = lo + (hi - lo) / 2;`, and the check passes.

### See what UBSan misses

In [`mean.c`](examples/mean.c), the declaration `struct stats s;` gives `count` and `total` no
value. GCC with `-Wall -Wextra -fsanitize=undefined` gives no warning and no report. The program
returns 0 at `-O0`. At `-O2`, it returns a wrong value that changes from run to run. The right
answer is 4.

```console
$ evo check mean.c
error[E3001]: read-of-uninitialized-object
  --> mean.c:7:9
   |
 7 |         s->count += 1;
   |         ^^^^^^^^^^^^^ read-of-uninitialized-object
   |
   = note: this operation failed on the executed path
$ evo explain E3001 | head -n 3
# E3001: read-of-uninitialized-object

The executed path reads object bytes that have not been initialized.
```

### Prove a compilation

```console
$ evo prove abs.c -o abs.s
checked from typed Core source to final assembly text: …/checked/record.json
```

Lean 4 checks each stage of this compilation, from typed Core source to AArch64 Linux assembly text.
If a check fails, `evo prove` writes no output. `abs(INT_MIN)` has no valid result in C, so the
checked assembly traps instead of returning a wrong value:

```asm
    subs w0, w1, w0
    b.vs .Labs_block4
    ...
.Labs_block4:
    brk #3004
```

`subs` computes `0 - a` and sets the overflow flag. On overflow, `b.vs` jumps to the trap.

### Give it to your agent

```console
$ claude mcp add evo -- evo mcp
```

The `evo` commands also write JSON with `--json`. [Agents](book/src/agents.md) shows the setup for
Claude Code and Codex.

## What it compiles correctly

<table>
  <tr>
    <td width="33%" align="center" valign="top"><a href="docs/images/showcase/doom.png"><img src="docs/images/showcase/doom.png" alt="Real Freedoom demo frame rendered by EvoCC-built Doom" width="320"></a><br><b>Doom / Freedoom</b><br>Headless replay<br><a href="tests/contracts/ladder-doom-receipt.json">results</a></td>
    <td width="33%" align="center" valign="top"><a href="docs/images/showcase/tinycc.svg"><img src="docs/images/showcase/tinycc.svg" alt="Reflective spheres ray-traced by a C program compiled with EvoCC-built TinyCC" width="320"></a><br><b>TinyCC paints reflections</b><br>Compiles a ray tracer<br><a href="tests/contracts/ladder-tinycc-receipt.json">results</a></td>
    <td width="33%" align="center" valign="top"><a href="docs/images/showcase/lua.svg"><img src="docs/images/showcase/lua.svg" alt="Color Mandelbrot image computed by EvoCC-built Lua" width="320"></a><br><b>Lua explores a fractal</b><br>Floating-point pixels<br><a href="tests/contracts/ladder-lua-receipt.json">results</a></td>
  </tr>
  <tr>
    <td width="33%" align="center" valign="top"><a href="docs/images/showcase/sqlite.svg"><img src="docs/images/showcase/sqlite.svg" alt="End of the SQLite veryquick test log: 0 errors out of 329803 tests" width="320"></a><br><b>SQLite</b><br>0 errors in 329,803 tests<br><a href="tests/contracts/ladder-sqlite-receipt.json">results</a></td>
    <td width="33%" align="center" valign="top"><a href="docs/images/showcase/jq.svg"><img src="docs/images/showcase/jq.svg" alt="jq make check log: all nine test programs pass" width="320"></a><br><b>jq</b><br>make check passes<br>69 of 70 C files by EvoCC<br><a href="tests/contracts/ladder-jq-receipt.json">results</a></td>
    <td width="33%" align="center" valign="top"><a href="docs/images/showcase/cjson.svg"><img src="docs/images/showcase/cjson.svg" alt="cJSON test program output: the example JSON, parsed and printed" width="320"></a><br><b>cJSON</b><br>216 unit tests, 0 failures<br><a href="tests/contracts/ladder-cjson-receipt.json">results</a></td>
  </tr>
  <tr>
    <td width="33%" align="center" valign="top"><a href="docs/images/showcase/linux.svg"><img src="docs/images/showcase/linux.svg" alt="Serial console of a Linux kernel that Kbuild built with make CC=evocc: the version banner names evocc 0.1.0, 4 CPUs start, init runs and the kernel powers down" width="320"></a><br><b>Linux 6.18</b><br>make CC=evocc; boots on 4 CPUs<br><a href="tests/contracts/kernel-direct-virt-receipt.json">results</a></td>
    <td width="33%" align="center" valign="top"><a href="docs/images/showcase/toybox.svg"><img src="docs/images/showcase/toybox.svg" alt="End of the Toybox test log: PASS lines for xxd and zcat" width="320"></a><br><b>Toybox</b><br>1,669 tests, same results as GCC<br><a href="tests/contracts/ladder-toybox-receipt.json">results</a></td>
    <td width="33%" align="center" valign="top"><a href="docs/images/showcase/mbedtls.svg"><img src="docs/images/showcase/mbedtls.svg" alt="Actual AES-GCM plaintext and ciphertext bytes with verified recovery and tamper rejection" width="320"></a><br><b>Mbed TLS seals pixels</b><br>Encrypt, restore, reject<br><a href="tests/contracts/ladder-mbedtls-receipt.json">results</a></td>
  </tr>
  <tr>
    <td width="33%" align="center" valign="top"><a href="docs/images/showcase/zstd.svg"><img src="docs/images/showcase/zstd.svg" alt="Real Lua fractal compressed and restored with Zstandard, with measured byte sizes" width="320"></a><br><b>Zstandard packs a fractal</b><br>Identical pixels<br><a href="tests/contracts/ladder-zstd-receipt.json">results</a></td>
    <td width="33%" align="center" valign="top"><a href="docs/images/showcase/zlib.svg"><img src="docs/images/showcase/zlib.svg" alt="Six colorful arcade sprites compressed by zlib and restored pixel-perfect, with measured byte sizes" width="320"></a><br><b>zlib ships a tiny arcade</b><br>Sprites restored intact<br><a href="tests/contracts/ladder-zlib-receipt.json">results</a></td>
    <td width="33%" align="center" valign="top"><a href="docs/images/showcase/polybench.svg"><img src="docs/images/showcase/polybench.svg" alt="Heatmap of the actual PolyBench FDTD-2D magnetic field after twenty steps" width="320"></a><br><b>PolyBench models a field</b><br>FDTD-2D simulation<br><a href="tests/contracts/ladder-polybench-receipt.json">results</a></td>
  </tr>
  <tr>
    <td width="33%" align="center" valign="top"><a href="docs/images/showcase/opentyrian.png"><img src="docs/images/showcase/opentyrian.png" alt="Actual scrolling-shooter replay frame from EvoCC-built OpenTyrian" width="320"></a><br><b>OpenTyrian</b><br>Three frames match GCC<br><a href="docs/images/showcase/README.md#three-native-c-games">results</a></td>
    <td width="33%" align="center" valign="top"><a href="docs/images/showcase/neverball.png"><img src="docs/images/showcase/neverball.png" alt="Actual Neverball level rendered by the EvoCC-built game with a disclosed material-macro fix" width="320"></a><br><b>Neverball</b><br>One disclosed source fix<br><a href="docs/images/showcase/README.md#three-native-c-games">results</a></td>
    <td width="33%" align="center" valign="top"><a href="docs/images/showcase/quakespasm.png"><img src="docs/images/showcase/quakespasm.png" alt="Real LibreQuake demo replay rendered by EvoCC-built Quakespasm" width="320"></a><br><b>Quakespasm / LibreQuake</b><br>3D demo replay<br><a href="docs/images/showcase/README.md#three-native-c-games">results</a></td>
  </tr>
</table>

Each image is program output, a plot of it or an excerpt of a recorded test log on AArch64
([capture notes and credits](docs/images/showcase/README.md),
[compatibility table](book/src/compatibility.md)). [On each target](#on-each-target) gives the
results on x86-64 and RISC-V64.

## How it works

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/pipeline-dark.svg">
    <img src="docs/images/readme/pipeline-light.svg" alt="C source, C-HIR, EvoIR, EvoMIR and assembly for AArch64, x86-64 or RISC-V64; evo check runs on EvoIR, where the proved rewrite rules also apply; on AArch64 Linux, Lean 4 checks every stage for evo prove" width="860">
  </picture>
</p>

- **C-HIR** keeps the meaning of C: types, evaluation order, which bytes are initialized and what
  each pointer may point to. `evo run` executes this level.
- **EvoIR** turns the undefined-behavior rules of C into explicit checks. `evo check` executes
  this level. An optimization can remove work, but never a check.
- **EvoMIR** treats the machine as data. Registers, calling conventions and instruction encodings
  are tables in [`targets/`](targets/), with one directory for each architecture.
- **Lean 4** proves the 62 rewrite rules of the optimizer. For `core-v1` on AArch64 Linux, five
  Lean checkers compare the input and output of each stage, and one theorem covers that chain.

The release compiler made this EvoIR and this assembly from [`abs.c`](examples/abs.c):

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/explicit-check-dark.svg">
    <img src="docs/images/readme/explicit-check-light.svg" alt="abs.c, then its EvoIR, then its AArch64 assembly, from the release compiler. In the EvoIR, the negation of a keeps the overflow rule as an explicit check: signed_sub_defined and ub.assume.signed_overflow. In the assembly, subs sets the overflow flag, b.vs branches on overflow, and brk #3004 stops the program." width="860">
  </picture>
</p>

## Where EvoCC fits

A sanitizer instruments one optimized build and reports a bug when that build reaches it.
CompCert proves its passes correct once, for every program in the C subset that it accepts. EvoCC
sits between the two. It compiles large real programs, keeps the rules of C explicit in every
stage and checks the path that a program runs. Lean 4 proves the rewrite rules of its optimizer
and, for a small subset, checks whole compilations.

## Add a proved optimization

In EqSat mode, a new optimization is an equality with a Lean 4 proof, not a new pass:

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/proved-rewrite-dark.svg">
    <img src="docs/images/readme/proved-rewrite-light.svg" alt="How a proved rewrite reaches the output: the rule x + 0 → x is in the registry; Lean 4 proves it for every bit width; the compiler proposes the rewrite with a certificate; an independent checker replays it. If the replay passes, the rewrite is used. If it fails, the original stays." width="860">
  </picture>
</p>

[Your First Proved Optimization](book/src/first-optimization.md) follows the rule `x + 0 → x`
through the registry, its Lean proof, the compiler and the checker, and runs it on a real program.

## Scope of 0.2.0

EvoCC 0.2.0 is a prototype.

- It compiles for four targets:

  | `--target` | Platform | Scope |
  | --- | --- | --- |
  | `aarch64-unknown-linux-gnu` | AArch64 Linux | Programs and the Linux kernel. The only target of `evo prove`. |
  | `aarch64-apple-darwin` | AArch64 macOS | Programs. |
  | `x86_64-unknown-linux-gnu` | x86-64 Linux | Userspace programs. |
  | `riscv64-unknown-linux-gnu` | RISC-V64 Linux (RV64GC, LP64D) | Userspace programs. |

  The tests run x86-64 programs under Rosetta and QEMU, and RISC-V64 programs under QEMU. The
  proof-required path refuses both targets with exit status 6.
- x86-64 and RISC-V64 have no kernel build. Each compile command of the kernel has a flag that EvoCC
  refuses on these targets, and its headers and inline assembly need more forms
  ([measurements](tests/contracts/userspace-probe-20261105.json)).
- toybox needs workarounds on x86-64 and RISC-V64, and Zstandard on x86-64, because EvoCC refuses
  some forms and flags that they use. The [measurements](tests/contracts/userspace-probe-20261105.json)
  list them.
- Its AArch64 code is 1.8 to 2.3 times the size of GCC `-O2` output on five library files, and it
  is not tuned for speed ([evaluation](book/src/evaluate.md)).
- `evo check` checks the path that a run takes, not all inputs. It runs programs that do not call
  the C library ([undefined behavior](book/src/undefined-behavior.md)).
- Proofs cover `core-v1`: integer functions with loops, `switch`, the narrow integer types and
  calls, without pointers, arrays, global objects, floating point or recursion, from typed Core
  source to AArch64 Linux assembly text. Parsing, assembly, linking and other C programs are not proved
  ([verification contract](spec/verification.md)).
- GNU C support is broad but not complete, and full kernel test acceptance is open. The changelog
  lists each [known limit](CHANGELOG.md#known-limits).
- The agent results use injected bugs in programs adapted from zlib, Zstandard and cJSON: one
  coding agent at low reasoning effort with two repetitions, and three chat models with three.
  They do not rank models or toolchains ([limits](book/src/evaluation-agents.md#limits)).

## x86-64 and RISC-V64 Linux

`--target=x86_64-unknown-linux-gnu` compiles C for x86-64 Linux userspace. Of 800 Csmith programs,
739 give the same checksum from EvoCC at `-O0`, from EvoCC at `-O2`, and from GCC 14 and Clang 19;
no checksum differs. The target compiles thread-local storage for a static executable, a PIE and a
shared object, inline assembly with operands in the subset of GCC's x86 constraints, with clobbers
and register variables by register name, and an over-aligned object next to a variable-length array;
the tests
[`x86_64_tls.rs`](crates/evocc/tests/x86_64_tls.rs),
[`x86_64_asm.rs`](crates/evocc/tests/x86_64_asm.rs),
[`x86_64_register_variables.rs`](crates/evocc/tests/x86_64_register_variables.rs) and
[`aligned_frames.rs`](crates/evocc/tests/aligned_frames.rs) compare the output with GCC 14 under
Rosetta and under QEMU. The target also compiles GNU vectors and `_Float16`.
[`vector_forms.rs`](crates/evocc/tests/vector_forms.rs) compares the output with GCC 14, and
[`vector_abi.rs`](crates/evocc/tests/vector_abi.rs) and
[`x86_64_half_boundary.rs`](crates/evocc/tests/x86_64_half_boundary.rs) cross each call in both
directions between builds of GCC 14, Clang 19 and EvoCC. `vector_abi.rs` leaves Clang 19 out
for the vectors that it passes another way than GCC 14.

`--target=riscv64-unknown-linux-gnu` compiles C for RISC-V64 Linux userspace (RV64GC, LP64D). All
220 programs of c-testsuite give the output that the suite expects in static, PIE and shared builds.
The target compiles thread-local storage, inline assembly with operands, `asm goto`,
`_Complex long double`, `_Float16` and GNU vectors.
[`riscv64_half_records.rs`](crates/evocc/tests/riscv64_half_records.rs) and
[`vector_abi.rs`](crates/evocc/tests/vector_abi.rs) cross each call in both directions between
builds of GCC 14, Clang 19 and EvoCC.

## Learn more

- [Architecture](ARCHITECTURE.md): the pipeline, crate interfaces and trust boundaries.
- [The EvoCC Book](book/src/SUMMARY.md): installation, a first program, undefined behavior, proofs
  and agents.
- [The paper](docs/paper.md): how agents built EvoCC, its design and its evaluation.
- [Specifications](spec/README.md): EvoIR, EvoMIR, the target tables and the verification contract.

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md). To report wrong code, open a pull request with a failing
test, or use the wrong-code issue template.

## License

Apache License 2.0. Copyright 2026 Haoran Wang, NexRidge. See [LICENSE](LICENSE), [NOTICE](NOTICE)
and [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
