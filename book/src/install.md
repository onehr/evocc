# Installation

You can install EvoCC in two ways. You can build EvoCC from source, or you can download a release.
Version 0.2.0 is source only. Version 0.1.0 has prebuilt archives, and it compiles for AArch64 only.

EvoCC runs on two hosts:

| Host | Target name |
|---|---|
| macOS on Apple silicon | `aarch64-apple-darwin` |
| Linux on 64-bit Arm | `aarch64-unknown-linux-gnu` |

From these hosts, a source build also compiles for `x86_64-unknown-linux-gnu` and
`riscv64-unknown-linux-gnu` ([headers and tools](#linux-headers-for-a-source-build)).

EvoCC writes its own assembly, but it uses the assembler, the linker and the C library of your
system to make a program. On macOS, install the Xcode Command Line Tools with
`xcode-select --install`. On Linux, install a C toolchain, for example the `gcc` package of your
distribution.

## Download a release

Release 0.1.0 on the [GitHub Releases page](https://github.com/onehr/evocc/releases) has one
archive for each host. The name of the archive is `evocc-<version>-<target>.tar.gz`. A file
`SHA256SUMS` beside the archives lists their SHA-256 digests.

These commands download version 0.1.0 for macOS, check the archive and unpack it:

```console
$ curl -LO https://github.com/onehr/evocc/releases/download/v0.1.0/evocc-0.1.0-aarch64-apple-darwin.tar.gz
$ curl -LO https://github.com/onehr/evocc/releases/download/v0.1.0/SHA256SUMS
$ grep evocc-0.1.0-aarch64-apple-darwin.tar.gz SHA256SUMS | shasum -a 256 -c -
$ tar xzf evocc-0.1.0-aarch64-apple-darwin.tar.gz
```

On Linux, use the name with `aarch64-unknown-linux-gnu`, and use `sha256sum -c -` in place of
`shasum -a 256 -c -`.

The archive holds one directory. The root holds the README, the files `LICENSE`, `NOTICE` and
`THIRD-PARTY-NOTICES.md`, and its own `SHA256SUMS`. Its `licenses/runtime/` directory holds the
license texts of the code from other projects inside the programs. Its `sysroot/` directory holds
the Linux headers for `--target=aarch64-unknown-linux-gnu`, and `sysroot/licenses/` holds the
license texts of the Debian packages that the headers come from. Its `bin/` directory holds the four programs of EvoCC:

| Program | What it does |
|---|---|
| `evo` | The commands to run, check, explain, prove and build. |
| `evocc` | The compiler. You use it like `cc`. |
| `evocc-checker` | The certificate checker. It replays each change of the optimizer ([Checked Optimization](optimization.md)). |
| `evoir-sem` | The Lean checker. It checks a compilation with proof ([Compiling with Proof](proof.md)). |

Add its `bin/` directory to your `PATH`, and check that the shell finds `evocc`:

```console
$ cd evocc-0.1.0-aarch64-apple-darwin
$ shasum -a 256 -c SHA256SUMS
$ export PATH="$PWD/bin:$PATH"
$ evocc --version
```

`evocc --version` prints two lines. The first line gives the version, the commit and the date of
the build. The second line gives the target that `evocc` makes code for by default.

The `export` line lasts until you close the shell. To keep it, add the line to your shell profile,
for example `~/.zshrc`, with the full path of the directory.

### A browser download on macOS

Apple has not notarized the programs. A browser download gets the attribute
`com.apple.quarantine`, and macOS can then refuse to run the programs. `tar` copies the attribute
to each file that it unpacks. `curl` does not set the attribute. `xattr -l` shows the attributes of
a file.

Clear the attribute from the archive before you unpack it:

```console
$ xattr -d com.apple.quarantine evocc-0.1.0-aarch64-apple-darwin.tar.gz
```

If you unpacked the archive already, clear the attribute from the whole directory:

```console
$ xattr -dr com.apple.quarantine evocc-0.1.0-aarch64-apple-darwin
```

### glibc on Linux

The Linux headers in the archive come from glibc 2.41. When a program that you compile with them
defines `_GNU_SOURCE`, these headers change the names of `strtol`, `scanf` and related functions to
new names, such as `__isoc23_strtol`. Only glibc 2.38 or later has these names. Such a program
needs glibc 2.38 or later to link and to run. On Debian 12, with glibc 2.36, the link stops with
``undefined reference to `__isoc23_strtol'``. [Hello, World!](hello.md#cross-compile-for-linux)
shows how to give another header root with `--sysroot`.

## Nightly builds

Nightly builds are paused until a hosted CI run passes. Use a stable release.

When the workflow runs, the
[rolling nightly prerelease](https://github.com/onehr/evocc/releases/tag/nightly) holds the
daily and manual builds of `main`. The workflow uses the packaging, the native smoke checks and
the cross-host object check of the stable releases. A run replaces the two archives
`evocc-nightly-<target>.tar.gz` and their `SHA256SUMS`. It does not make a new release each day.
The directory inside each archive names the version of the compiler. Check the digest before you
unpack an archive, as for a stable release.

A nightly build is not a stable release. Its release notes name the source commit, and
`evocc --version` prints the version and the commit of the compiler. Stable releases have
`vX.Y.Z` tags.

## Build from source

To build EvoCC from source, you need:

- Git;
- Rust, installed with [rustup](https://rustup.rs). The file `rust-toolchain.toml` selects the
  right version for you;
- Lean, installed with [elan](https://github.com/leanprover/elan), if you want `evoir-sem`. The
  file `lean/lean-toolchain` selects the right version;
- 25 GiB of free disk space. Check it with `df -h .` before you build.

Clone the repository and build the command program, the compiler and the certificate checker:

```console
$ git clone https://github.com/onehr/evocc.git
$ cd evocc
$ cargo build --release --offline --locked -p evocc -p evocc-proofcheck
```

The build is offline: the three Rust libraries that EvoCC uses are in the repository, in `vendor/`.
`--locked` makes Cargo use the versions in `Cargo.lock`, as the release build does. Cargo writes
`evo`, `evocc` and `evocc-checker` to `target/release/`.

Then build the Lean checker. Run Lake from inside the `lean` directory. The first build takes a
long time:

```console
$ (cd lean && lake build 2>&1 | tail -n 1)
Build completed successfully (728 jobs).
```

Lake writes `evoir-sem` to `lean/.lake/build/bin/`. Add both directories to your `PATH`:

```console
$ export PATH="$PWD/target/release:$PWD/lean/.lake/build/bin:$PATH"
```

Now `evocc --version` works as in the release. A build of commit `ab9cca9ed518` on macOS prints:

```console
$ evocc --version
evocc 0.2.0 (ab9cca9ed518 2026-11-04)
Target: aarch64-apple-darwin
```

Your build prints the commit and the date of your checkout.

### Linux headers for a source build

A source build looks for Linux headers in `sysroot/aarch64-unknown-linux-gnu/` of the checkout. On
Linux, when that directory is absent, `evocc` reads the headers of your system. On macOS,
`--target=aarch64-unknown-linux-gnu` needs that directory or another root that `--sysroot` names.
`tools/export-sysroot.sh` writes the directory from the sealed build image. The script needs the
image `evo-nexlab:sealed-20260810`, and Apple `container` on macOS or Docker on Linux. It stops
when the image has another digest than
[the contract](https://github.com/onehr/evocc/blob/main/contracts/sysroot-aarch64-unknown-linux-gnu.json)
pins:

```console
$ tools/export-sysroot.sh
```

Without that image, give another root with `--sysroot=DIR`. The file `DIR/usr/include/stdio.h` must
exist. The root file system of a Debian 13 system for the target is such a root. The Dockerfiles of
the images are in `.toolchain/`, and `EVOCC_SYSROOT_IMAGE` makes the script use another image.

For `--target=x86_64-unknown-linux-gnu` the directory is `sysroot/x86_64-unknown-linux-gnu/`.
`tools/export-sysroot.sh --target x86_64-unknown-linux-gnu` writes it from the image
`evo-nexlab-amd64:sealed`. On macOS the driver assembles and links in that image, which runs under
Rosetta or QEMU. On another host, name a GCC for x86-64 Linux with `--assembler=COMMAND` and
`--linker=COMMAND`. The 0.1.0 archives do not hold this target.

For `--target=riscv64-unknown-linux-gnu` the directory is `sysroot/riscv64-unknown-linux-gnu/`.
`tools/export-sysroot.sh --target riscv64-unknown-linux-gnu` writes it from the image
`evo-riscv64-probe:20261028`. On Linux the driver assembles and links with `riscv64-linux-gnu-gcc`,
and on macOS with the GCC of that image. `EVOCC_SYSROOT` does not apply to this target. The 0.1.0
archives do not hold this target.

The rest of this book calls the four programs by their names, `evo`, `evocc`, `evocc-checker` and
`evoir-sem`, and expects them on your `PATH`.
