# Compiling with Proof

Tests can show that a compiler works on the programs that you tried. They cannot show that it works
on the next one. For a small subset of C, EvoCC can do more. It checks the actual compilation, stage
by stage, with checkers that are proved in Lean. One theorem covers the whole chain, from the C
function to the final assembly text. If any check refuses, EvoCC writes no output.

## What you need

You need the Lean checker, `evoir-sem`. It is in the release archive. A source build makes it with
Lake ([Installation](install.md#build-from-source)).

You also need a function in the checked subset. Its name is `core-v1`. In short, it covers
integer functions:

- the types `int`, `long` and `long long`, signed and unsigned, and for a parameter, a result, a
  local, a cast or an operand also `_Bool`, `char`, `signed char`, `unsigned char`, `short` and
  `unsigned short`;
- arithmetic, bitwise, comparison, conditional and logical operators, and casts between these
  types;
- local variables, `if`, `while`, `do`, `for`, `switch`, `break`, `continue` and `return`;
- direct calls to other functions in the subset, with no recursion.

Pointers, arrays, structures, global variables, floating point, `goto` and calls to
outside functions are not in the subset. The
[verification contract, section 2](https://github.com/onehr/evocc/blob/main/spec/verification.md#2-the-checked-subset-core-v1)
gives the full list.

## Compile `abs` with proof

Make a file `abs.c`. It holds the same function as `abs` in musl, a C library:

```c
int abs(int a) {
    return a > 0 ? a : -a;
}
```

Compile it with proof:

```console
$ evo prove abs.c -o abs.s
checked from typed Core source to final assembly text: $TMPDIR/evo-proof-56160-1793355716758725000/checked/record.json
```

`$TMPDIR` stands for the temporary directory of the host. The temporary path changes on each run.
`abs.s` holds the checked assembly. The command selects all defined functions by default. Repeat
`--entry NAME` to select entries; each function in the output must still be an entry. The command
uses Linux AArch64, `-O0` and `-fno-builtin`. [Agent Interfaces](agents.md#command-records) gives
the order in which it looks for `evoir-sem`. After a failure, it keeps the proof directory and
prints its path. For the commands below, link `proof-abs` to the `checked` directory of your run:

```console
$ ln -s $TMPDIR/evo-proof-56160-1793355716758725000/checked proof-abs
```

The assembly uses `subs` and `b.vs`. For `a` equal to `INT_MIN`, `-a` overflows, so `abs(INT_MIN)`
jumps to `brk #3004` and stops. It cannot return a wrong number. The proof covers this: the checked
program behaves as the C source, and the C source says that this case is undefined behavior.

## Read the record

The directory `proof-abs` holds the inputs of each check, the log of each check, the published
assembly and the record:

```console
$ ls proof-abs proof-abs/inputs proof-abs/checks
proof-abs:
checks
inputs
output.s
record.json

proof-abs/checks:
allocation-abs.err
allocation-abs.out
frame-emission-abs.err
frame-emission-abs.out
lowering-abs.err
lowering-abs.out
pipeline-abs.err
pipeline-abs.out
source-to-evoir-abs.err
source-to-evoir-abs.out

proof-abs/inputs:
allocation.json
asm-ast.json
assembly.s
evoir.evo
post-ssa-evomir.json
source-abs.json
ssa-evomir.json
```

`record.json` is JSON. These commands use `jq` to read it. The top of the record gives the result:

```console
$ jq '{schema, result, scope, all_stages_checked, profile, target}' proof-abs/record.json
{
  "schema": "evocc-proof-required-record-v1",
  "result": "CHECKED_TO_FINAL_ASSEMBLY",
  "scope": "checked from typed Core source to final assembly text",
  "all_stages_checked": true,
  "profile": "core-v1",
  "target": "aarch64-unknown-linux-gnu"
}
```

The record has one row for each stage:

```console
$ jq -c '.stages[] | {id, status}' proof-abs/record.json
{"id":"source-to-evoir","status":"CHECKED"}
{"id":"rewrite","status":"NOT_CHECKED"}
{"id":"lowering","status":"CHECKED"}
{"id":"allocation","status":"CHECKED"}
{"id":"frame-emission","status":"CHECKED"}
{"id":"pipeline","status":"CHECKED"}
```

Each stage compares the input and the output of one part of the compiler:

| Stage | What the checker compares |
|---|---|
| `source-to-evoir` | The typed C source and the EvoIR |
| `rewrite` | Each step of the optimizer. It is `NOT_CHECKED` here, because we did not use `-Oeq-scalar`. |
| `lowering` | The EvoIR and the machine IR, EvoMIR |
| `allocation` | The EvoMIR before and after register allocation |
| `frame-emission` | The allocated EvoMIR and the assembly, byte for byte |
| `pipeline` | All stages together, for the one theorem |

Each accepted check wrote one line:

```console
$ jq -r '.stages[] | .results[]?.report' proof-abs/record.json
STAGE_ACCEPTED stage=source-to-evoir entry=abs route=leaf scope=source-to-evoir
STAGE_ACCEPTED stage=lowering entry=abs scope=evoir-to-post-ssa-mir
STAGE_ACCEPTED stage=allocation entry=abs functions=1 scope=post-ssa-mir-to-allocated-mir
STAGE_ACCEPTED stage=frame-emission entry=abs functions=1 bytes=448 scope=allocated-mir-to-assembly-text
PIPELINE_ACCEPTED entry=abs rewrites=0 functions=1 scope=source-to-assembly-text
```

The record binds the result to exact bytes. Each input has a SHA-256 digest, and the output too:

```console
$ jq '.output' proof-abs/record.json
{
  "path": "output.s",
  "sha256": "ce171b91ef53c28f6b955d43f6ea0fc4083f2dfb671fd8d7bcf47d22e65a7b87",
  "checked": true,
  "note": "frame-emission checked these bytes: the printed assembly AST is equal to them."
}
$ shasum -a 256 proof-abs/output.s
ce171b91ef53c28f6b955d43f6ea0fc4083f2dfb671fd8d7bcf47d22e65a7b87  proof-abs/output.s
```

Your digest can be different, because the version of EvoCC is part of the assembly text. The two
digests on your machine must be equal.

## What you still trust

A proof always rests on something. The record lists it:

```console
$ jq -r '.trusted[]' proof-abs/record.json
preprocessing, parsing, elaboration and typed source export
the Lean kernel, which checks the theorems, and the compiled Lean checker with the Lean compiler, its runtime and the host toolchain
the readers of the input files
the printer of the assembly AST (EvoIR.Asm.File.print)
the Lean semantics of typed Core C and of the AArch64 subset
the ABI entry assumption (EvoIR.Asm.Proof.AbiSourceEntry): the caller obeys the AArch64 procedure call standard and gives sufficient stack; for an argument of width w, only the low w bits of its register or 8-byte stack slot are equal to the argument, and the other bits are arbitrary
the assembler, the linker, the runtime libraries and the hardware
```

The optimizer, the instruction selector, the register allocator and the Rust code that writes the
assembly are not on this list. They propose a result, and the checkers decide.

## Pin the checker

A check is only as good as the checker that ran it. `--proof-checker-sha256` pins the checker: EvoCC
refuses to run a checker with another digest. Take the digest from a source that you trust, such as
the `SHA256SUMS` file of the release. Here we take it from the file itself:

```console
$ CHECKER_SHA256=$(shasum -a 256 "$(command -v evoir-sem)" | cut -d' ' -f1)
$ evocc --target=aarch64-unknown-linux-gnu --emit=asm --proof-required=proof-pinned \
    --proof-checker="$(command -v evoir-sem)" --proof-checker-sha256="$CHECKER_SHA256" \
    --core-entry=abs -O0 -fno-builtin abs.c > abs.s
evocc: proof-required result: CHECKED_TO_FINAL_ASSEMBLY: checked from typed Core source to final assembly text; record proof-pinned/record.json
$ jq '.checker_digest_pinned' proof-pinned/record.json
true
```

## Check a loop

A loop has no fixed number of steps, so the checker cannot run it for every input. It needs one fact
for the head of each loop: which variable of the C function each value of the EvoIR block holds.
These facts are the *cutpoints*. EvoCC writes them for you, because the compiler knows which
variable each block parameter holds. Make a file `loop.c`:

```c
int sum_to(int n) {
    int total = 0;
    for (int i = 1; i <= n; i++)
        total += i;
    return total;
}
```

```console
$ evo prove loop.c -o loop.s
checked from typed Core source to final assembly text: $TMPDIR/evo-proof-29539-1793479670386606000/checked/record.json
$ ln -s $TMPDIR/evo-proof-29539-1793479670386606000/checked proof-loop
$ jq -r '.stages[] | .results[]?.report' proof-loop/record.json | head -n 1
STAGE_ACCEPTED stage=source-to-evoir entry=sum_to route=loop scope=source-to-evoir
$ cat proof-loop/inputs/proposal-sum_to.json
["core-cutpoints-v1",1024,[
  [0,"entry",[[1,"int",false,true]],[[0,1,"int"]]],
  [2,"b1",[[3,"int",false,true],[2,"int",false,true],[1,"int",false,true]],[[5,2,"int"],[4,1,"int"],[3,3,"int"]]]
]]
```

The first row is the entry of `sum_to`. The second row is the test of the `for` loop, in the block
`b1`. A row lists the variables in scope, as `[symbol, type, const, has a value]`, and the block
parameter that holds each variable, as `[parameter, symbol, type]`. The number `1024` bounds the
steps of the check.

The proposal is not trusted. The checker checks it, so a wrong proposal can make a check fail, but
it cannot make a wrong result pass.

A variable that the source declares after a loop is not in the row of that loop, but the block of
the loop head still carries it. Make a file `two.c`:

```c
int two(int n) {
    int s = 0;
    for (int i = 0; i < n; i++)
        s += i;
    int t = n;
    for (int j = 0; j < n; j++)
        t += s;
    return t;
}
```

```console
$ evo prove two.c -o two.s
checked from typed Core source to final assembly text: $TMPDIR/evo-proof-40864-1793493832868791000/checked/record.json
$ ln -s $TMPDIR/evo-proof-40864-1793493832868791000/checked proof-two
$ jq -r '.stages[] | .results[]?.report' proof-two/record.json | head -n 1
STAGE_ACCEPTED stage=source-to-evoir entry=two route=loop scope=source-to-evoir
$ cat proof-two/inputs/proposal-two.json
["core-cutpoints-v3",1024,[
  [0,"entry",[[1,"int",false,true]],[[0,1,"int"]],[]],
  [2,"b1",[[3,"int",false,true],[2,"int",false,true],[1,"int",false,true]],[[7,"unset","int"],[6,2,"int"],[5,1,"int"],[4,3,"int"]],[]],
  [5,"b5",[[5,"int",false,true],[4,"int",false,true],[2,"int",false,true],[1,"int",false,true]],[[29,2,"int"],[28,4,"int"],[27,1,"int"],[26,5,"int"]],[]]
]]
```

The parameter `7` of the first loop holds `t` before the source declares it. Its value is
`uninitialized`, and no variable of the C function holds that value. The row names the parameter as
`[7,"unset","int"]`, and the proof relates it to nothing: the checker accepts the loop only if the
code of the loop passes the value on and never reads it.

## Check a switch

A `switch` runs the statements of its body from the matching label to the end of the body, so a case
without `break` falls through to the next one. Make a file `days.c`:

```c
int days(int month, int leap) {
    int n = 31;
    switch (month) {
    case 2:
        n = 28;
        if (leap)
            n = 29;
        break;
    case 4:
    case 6:
    case 9:
    case 11:
        n = 30;
    }
    return n;
}
```

```console
$ evo prove days.c -o days.s
checked from typed Core source to final assembly text: $TMPDIR/evo-proof-84993-1793607542866696000/checked/record.json
$ ln -s $TMPDIR/evo-proof-84993-1793607542866696000/checked proof-days
$ jq -r '.stages[] | .results[]?.report' proof-days/record.json | head -n 1
STAGE_ACCEPTED stage=source-to-evoir entry=days route=leaf scope=source-to-evoir
```

The compiler tests `month` against each constant in order. The checker compares this chain of tests
with the source for every value of `month` and `leap`. A loop in a case is checked as any other loop.

## Check a narrow local

The sum `c + 3` has type `int`. The assignment converts it back to `unsigned char`, so `c` wraps at
256. Make a file `wrap.c`:

```c
int wrap(int n) {
    unsigned char c = 250;
    for (int i = 0; i < n; i++)
        c += 3;
    return c;
}
```

```console
$ evo prove wrap.c -o wrap.s
checked from typed Core source to final assembly text: $TMPDIR/evo-proof-17251-1793656029406535000/checked/record.json
$ ln -s $TMPDIR/evo-proof-17251-1793656029406535000/checked proof-wrap
$ jq -r '.stages[] | .results[]?.report' proof-wrap/record.json | head -n 1
STAGE_ACCEPTED stage=source-to-evoir entry=wrap route=loop scope=source-to-evoir
$ cat proof-wrap/inputs/proposal-wrap.json
["core-cutpoints-v1",1024,[
  [0,"entry",[[1,"int",false,true]],[[0,1,"int"]]],
  [2,"b1",[[3,"int",false,true],[2,"uchar",false,true],[1,"int",false,true]],[[6,2,"uchar"],[5,1,"int"],[4,3,"int"]]]
]]
```

The row of the loop head gives the variable `c` the type `uchar`.

## Check a narrow result

A function may return a type below `int`. AAPCS64 leaves the bits above the width of the result open,
so the checker compares the low bits of `w0` with the result. A caller compiled by GCC 14 reads bit 0
of a `_Bool` in a condition and the whole byte in arithmetic. The checker therefore compares the whole
byte of a `_Bool`, which must be 0 or 1. Make a file `odd.c`:

```c
_Bool odd(int n) {
    _Bool b = 0;
    for (int i = 0; i < n; i++)
        b = !b;
    return b;
}
```

```console
$ evo prove odd.c -o odd.s
checked from typed Core source to final assembly text: $TMPDIR/evo-proof-15254-1793708108949718000/checked/record.json
$ grep -B2 -A2 ret odd.s
    mov w0, w1
    ldp x29, x30, [sp], #16
    ret
.Lodd_block5:
    brk #3004
```

Every path sets `w1` with `cset`, so `w0` holds 0 or 1. A checked function that calls `odd` must
extend the result before it reads more than the low bits.

## Check a narrow parameter

A function may take a type below `int`. AAPCS64 leaves the bits above the width of the argument
open, so the checker proves the function for every value of these bits. A function that reads them
without an extension is refused. A checked caller passes a narrow argument as its register holds it.
Make a file `widen.c`:

```c
int widen(signed char c, unsigned char k) {
    return c * k;
}
```

```console
$ evo prove widen.c -o widen.s
checked from typed Core source to final assembly text: $TMPDIR/evo-proof-17259-1793767454934104000/checked/record.json
$ grep -A6 '^.Lwiden_block0:' widen.s
.Lwiden_block0:
    sxtb w0, w0
    uxtb w1, w1
    smull x2, w0, w1
    sbfx x3, x2, #0, #32
    cmp x2, x3
    b.ne .Lwiden_block1
```

## See a refusal

A refusal is a normal result. It means that a check did not succeed, so EvoCC publishes nothing.
In the outputs below, `$REPO` stands for the checkout that holds `evoir-sem`. The caret run under
each command line is as long as the line with its placeholders.

A pointer is outside the subset. Make a file `first.c`:

```c
int first(const int *values) {
    return values[0];
}
```

```console
$ evocc --target=aarch64-unknown-linux-gnu --emit=asm --proof-required=proof-first \
    --proof-checker="$(command -v evoir-sem)" --core-entry=first -O0 -fno-builtin first.c; echo "exit status $?"
error: proof-required compilation refused: entry `first` is outside core-v1: Type; no output was written
  --> <command-line>:1:1
   |
 1 | --target=aarch64-unknown-linux-gnu --emit=asm --proof-required=proof-first --proof-checker=$REPO/lean/.lake/build/bin/evoir-sem --core-entry=first -O0 -fno-builtin first.c
   | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ proof-required compilation refused: entry `first` is outside core-v1: Type; no output was written
   |
exit status 6
$ ls proof-first
ls: proof-first: No such file or directory
```

A loop can still be refused. Make a file `dead.c`:

```c
int dead(int n) {
    int s = 0;
    if (0) {
        for (int i = 0; i < n; i++)
            s += i;
    }
    return s;
}
```

```console
$ evocc --target=aarch64-unknown-linux-gnu --emit=asm --proof-required=proof-dead \
    --proof-checker="$(command -v evoir-sem)" --core-entry=dead -O0 -fno-builtin dead.c; echo "exit status $?"
error: proof-required compilation refused: stage source-to-evoir for entry `dead` rejected: STAGE_REJECTED stage=source-to-evoir entry=dead no checked source-to-EvoIR correspondence; no output was written
  --> <command-line>:1:1
   |
 1 | --target=aarch64-unknown-linux-gnu --emit=asm --proof-required=proof-dead --proof-checker=$REPO/lean/.lake/build/bin/evoir-sem --core-entry=dead -O0 -fno-builtin dead.c
   | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ proof-required compilation refused: stage source-to-evoir for entry `dead` rejected: STAGE_REJECTED stage=source-to-evoir entry=dead no checked source-to-EvoIR correspondence; no output was written
   |
exit status 3
$ ls proof-dead proof-dead/checks
proof-dead:
checks
inputs

proof-dead/checks:
source-to-evoir-dead.err
source-to-evoir-dead.out
$ ls proof-dead/inputs/proposal-dead.json
ls: proof-dead/inputs/proposal-dead.json: No such file or directory
```

`dead` is in the subset, but the compiler removes the loop under `if (0)`. The EvoIR has no block
for the loop, so EvoCC has no head to name and writes no proposal, and the checker has no
correspondence for the source loop. A loop that the compiler keeps is checked, as `two` shows. After
a refusal, `inputs/` and `checks/` stay for diagnosis, but there is no `output.s` and no
`record.json`.

Two forms of the subset are still refused:

- A loop under `if (0)`, as above.
- A left shift of a signed type. It is outside the subset (exit status 6).

To check a proposal of your own, pass `--proof-proposal=NAME=PATH` to `evocc`. The file replaces the
proposal that EvoCC writes for `NAME`, and the checker decides it like any other. Here we change one
link of the proposal of `sum_to`:

```console
$ sed 's/\[5,2,"int"\]/[5,1,"int"]/' proof-loop/inputs/proposal-sum_to.json > wrong.json
$ evocc --target=aarch64-unknown-linux-gnu --emit=asm --proof-required=proof-wrong-link \
    --proof-checker="$(command -v evoir-sem)" --proof-proposal=sum_to=wrong.json \
    --core-entry=sum_to -O0 -fno-builtin loop.c; echo "exit status $?"
error: proof-required compilation refused: stage source-to-evoir for entry `sum_to` rejected: STAGE_REJECTED stage=source-to-evoir entry=sum_to no checked source-to-EvoIR correspondence; no output was written
  --> <command-line>:1:1
   |
 1 | --target=aarch64-unknown-linux-gnu --emit=asm --proof-required=proof-wrong-link --proof-checker=$REPO/lean/.lake/build/bin/evoir-sem --proof-proposal=sum_to=wrong.json --core-entry=sum_to -O0 -fno-builtin loop.c
   | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ proof-required compilation refused: stage source-to-evoir for entry `sum_to` rejected: STAGE_REJECTED stage=source-to-evoir entry=sum_to no checked source-to-EvoIR correspondence; no output was written
   |
exit status 3
```

[Section 2.3 of the verification contract](https://github.com/onehr/evocc/blob/main/spec/verification.md#23-entries-and-proposals)
describes the format of a proposal.

A checker with the wrong digest does not run:

```console
$ evocc --target=aarch64-unknown-linux-gnu --emit=asm --proof-required=proof-wrong \
    --proof-checker="$(command -v evoir-sem)" --proof-checker-sha256=0000000000000000000000000000000000000000000000000000000000000000 \
    --core-entry=abs -O0 -fno-builtin abs.c; echo "exit status $?"
error: proof-required compilation refused: checker digest 8bb2feaedf2bd5af2f025033868ced24eac187d12f73655fec6ffe34e805f97c is not the pinned digest 0000000000000000000000000000000000000000000000000000000000000000; no output was written
  --> <command-line>:1:1
   |
 1 | --target=aarch64-unknown-linux-gnu --emit=asm --proof-required=proof-wrong --proof-checker=$REPO/lean/.lake/build/bin/evoir-sem --proof-checker-sha256=0000000000000000000000000000000000000000000000000000000000000000 --core-entry=abs -O0 -fno-builtin abs.c
   | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ proof-required compilation refused: checker digest 8bb2feaedf2bd5af2f025033868ced24eac187d12f73655fec6ffe34e805f97c is not the pinned digest 0000000000000000000000000000000000000000000000000000000000000000; no output was written
   |
exit status 5
```

EvoCC never writes over an old proof directory:

```console
$ evocc --target=aarch64-unknown-linux-gnu --emit=asm --proof-required=proof-abs \
    --proof-checker="$(command -v evoir-sem)" --core-entry=abs -O0 -fno-builtin abs.c; echo "exit status $?"
error: proof-required compilation refused: cannot create `proof-abs`: File exists (os error 17); no output was written
  --> <command-line>:1:1
   |
 1 | --target=aarch64-unknown-linux-gnu --emit=asm --proof-required=proof-abs --proof-checker=$REPO/lean/.lake/build/bin/evoir-sem --core-entry=abs -O0 -fno-builtin abs.c
   | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ proof-required compilation refused: cannot create `proof-abs`: File exists (os error 17); no output was written
   |
exit status 4
```

The exit status tells you the kind of refusal:

| Exit status | Meaning |
|---|---|
| 0 | Each check accepted. `output.s` and `record.json` exist. |
| 1 | The command line is wrong, or the compilation failed before the proof inputs existed. |
| 3 | A stage checker rejected an entry. Standard error names the stage. |
| 4 | A proof input is missing or changed, the checker does not support an input, or the directory exists. |
| 5 | The checker is missing, has the wrong digest, failed or timed out. |
| 6 | The program is outside the subset. |

There is no fallback. A refusal never turns into an ordinary compilation, and an ordinary
compilation never gets a proof label.

## What the theorem says

The theorem is `checkPipeline_sound`. In words: if the pipeline check accepts the files of a
compilation, then the printed assembly is the published text, and the assembly *refines* the C
source. For every list of arguments of the right types, and for every caller that follows the
AArch64 calling convention:

- if the assembly stops, the source stops with the same observation: the same returned bits, or
  the same diagnostic, such as `E3004`;
- if the assembly runs forever, the source runs forever too;
- the assembly never reaches a state where it cannot continue.

A function that returns a value also leaves the caller's state as it found it: the stack pointer, the
frame pointer `x29`, the link register `x30`, the registers `x19` to `x28` and the stack memory
above the entry stack pointer have their entry values.

The Lean kernel checks the theorem once, for all inputs. Each compilation then runs only the
compiled checker. The theorem uses no axiom beyond the three standard axioms of Lean.
[Section 5 of the verification contract](https://github.com/onehr/evocc/blob/main/spec/verification.md#5-the-pipeline-theorem)
states it in full, and
[section 7](https://github.com/onehr/evocc/blob/main/spec/verification.md#7-proof-required-mode)
describes proof-required mode.
