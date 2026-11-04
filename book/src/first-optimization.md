# Your First Proved Optimization

Start with `x + 0 → x`. In EqSat mode, you specify an equality instead of writing a new pass
over the whole program. Lean proves the rule. A separate checker checks each use of it.

EvoCC ships this rule, so you can follow each step without a change to the compiler.

## 1. Choose an equality with a clear scope

The rule in [the registry](https://github.com/onehr/evocc/blob/main/spec/evoir.md#116-what-is-shared-and-what-is-not) is:

```text
p0_001_add_zero_rhs add(?x,const_like(?x,0)) => ?x when true
```

`?x` matches a value. `const_like(?x,0)` matches zero with the same bit width. `when true` means
this rule needs no extra fact. It does not bypass the type or eligibility checks. The integer
EqSat profile admits widths from 1 to 64 bits; floating-point values, memory operations and
poison-tainted regions are outside this rule's scope.

Here is the function from [`examples/add_zero.c`](https://github.com/onehr/evocc/blob/main/examples/add_zero.c):

```c
unsigned int add_zero(unsigned int x)
{
    return x + 0u;
}
```

Use unsigned arithmetic for this first example. Its result wraps modulo `2^32` on both supported
targets. The rule holds for every input, including `4294967295u`. The example's `main` checks 0,
42 and that maximum value. These checks show that the program runs; they do not prove the rule.

## 2. Prove the registered rule

[`examples/AddZero.lean`](https://github.com/onehr/evocc/blob/main/examples/AddZero.lean) contains this proof:

```lean
import EvoIR.Proofs.Rules

open EvoIR

theorem add_zero_example : RuleCovered rule_p0_001_add_zero_rhs := by
  intro Γ out σ F R lhs hl hF hR hc
  by_cases hw : Γ "x" = out
  · subst hw
    simp_all [rule_p0_001_add_zero_rhs, denotePat, denoteRhs, elabPat,
      denoteOp, CondHolds]
  · simp [rule_p0_001_add_zero_rhs, denotePat, elabPat, hw] at hl

#print axioms add_zero_example
```

[`RuleCovered`](https://github.com/onehr/evocc/blob/main/lean/EvoIR/Rule.lean) states that the two patterns have the same value for every
well-typed substitution that meets the rule's conditions. The proof handles two cases. If `x`
has the result width, bit-vector addition by zero is the identity. If it does not, the left
pattern cannot be well typed. This is a proof for all widths, not a loop over test values.

After the [source build](https://github.com/onehr/evocc/blob/main/CONTRIBUTING.md#build), run from the repository root:

```sh
(cd lean && lake env lean ../examples/AddZero.lean)
```

Expected output:

```text
'add_zero_example' depends on axioms: [propext, Quot.sound]
```

There is no `sorry`, new axiom or `native_decide` in this proof.

## 3. Connect the rule to the compiler and checker

Use the integration points of the shipped rule as a model for your own rule. Do not add the same
rule a second time.

| Part | Where to look | What it does |
|---|---|---|
| Contract | [EvoIR registry](https://github.com/onehr/evocc/blob/main/spec/evoir.md#116-what-is-shared-and-what-is-not) | Gives the rule a stable ID, patterns and conditions. The registry has a version and digest. |
| Producer | [`registry_table.rs`](https://github.com/onehr/evocc/blob/main/crates/evocc-eqopt/src/registry_table.rs) | Holds the rule as a row. `tools/registry_to_rust.py` writes the row from the registry. [`fire`](https://github.com/onehr/evocc/blob/main/crates/evocc-eqopt/src/registry.rs) matches it and proposes an alias of the other operand. |
| Certificate | [`row_rewrite`](https://github.com/onehr/evocc/blob/main/crates/evocc-eqopt/src/evp1.rs) | Matches the row again against the region. Records `p0_001_add_zero_rhs` and the binding of `?x`. |
| Independent replay | [`registry.rs`](https://github.com/onehr/evocc/blob/main/crates/evocc-proofcheck/src/registry.rs) | Holds the rule as a pattern, written by hand. The replay of `evocc-replay` checks the operation, operand order, same-width zero and replacement without trusting the producer. |
| Theorem | [`sound_p0_001_add_zero_rhs`](https://github.com/onehr/evocc/blob/main/lean/EvoIR/Proofs/Rules.lean) | Proves `RuleCovered` for the registered rule. The example above expands its proof template. |

The producer's row:

```rust
Rule { name: "p0_001_add_zero_rhs", first: 0, lhs: Pat::Op("add", &[Pat::Var("x"), Pat::ConstLike("x", 0)]), rhs: Rhs::Class("x"), when: Cond::True },
```

The checker's row, written by hand:

```rust
Rule::new("p0_001_add_zero_rhs", Pat::Op("add", &[X, ZERO]), Rhs::Class("x"), TRUE),
```

The checker also checks the binding, types and replacement. The producer does not get to declare
its own proposal correct. [Add a rule](#5-add-a-rule) shows the whole change for a new rule.

The replay does not depend on EvoIR. [`toy_language.rs`](https://github.com/onehr/evocc/blob/main/crates/evocc-replay/tests/toy_language.rs)
replays the certificates of a second language, natural-number expressions with their own rules.

## 4. See the change in a real program

On an AArch64 macOS or Linux host, compile the same C file with `-O0`, then with
`-O0 -Oeq-scalar`. Both builds keep native UB checks enabled. `-O0` holds the other optional
optimizations off so this comparison isolates EqSat. Set `target` to
`aarch64-unknown-linux-gnu` on Linux. Run from the repository root after the source build:

```sh
export PATH="$PWD/target/release:$PATH"
target=aarch64-apple-darwin
out=$(mktemp -d)
checker="$PWD/target/release/evocc-checker"
checker_sha=$(shasum -a 256 "$checker" | awk '{print $1}')
evo check examples/add_zero.c
evocc --target="$target" -O0 --emit=evoir examples/add_zero.c > "$out/before.evo"
evocc --target="$target" -O0 -Oeq-scalar --eq-checker="$checker" \
  --eq-checker-sha256="$checker_sha" --eq-proof-dir="$out/proof" \
  --emit=evoir examples/add_zero.c > "$out/after.evo"
```

The digest selects the checker from your trusted local build. Hashing an untrusted download
does not make it trusted. The proof directory must be new for each compilation.

Inside `add_zero`, the result changes from:

```text
%v3 = const.bits<32> 0
%v4 = add.bits<32> %v0, %v3
ret %v4, %v1, %v2
```

to:

```text
%v3 = const.bits<32> 0
ret %v0, %v1, %v2
```

The unused constant remains in EvoIR. The shared backend removes it. The memory and world
tokens are unchanged. `proof/000.proof.evp` names `p0_001_add_zero_rhs`;
`proof/chain.json` records `CHANGED`, then `UNCHANGED`, with publication `VERIFIED`.

The driver already checked each transaction. You can replay its certificates separately:

```sh
for before in "$out"/proof/*.before.evo; do
    prefix=${before%.before.evo}
    "$checker" "$before" "$prefix.after.evo" "$prefix.proof.evp" || exit 1
done
```

Both checker calls exit 0 without output. Now emit assembly and run both programs. `cc` only
assembles and links these files; EvoCC compiled the C source:

```sh
evocc --target="$target" -O0 --emit=asm examples/add_zero.c > "$out/before.s"
evocc --target="$target" -O0 -Oeq-scalar --eq-checker="$checker" \
  --eq-checker-sha256="$checker_sha" --emit=asm examples/add_zero.c > "$out/after.s"
diff -u "$out/before.s" "$out/after.s" || test "$?" -eq 1
cc "$out/before.s" -o "$out/before"
cc "$out/after.s" -o "$out/after"
"$out/before"; echo "before: $?"
"$out/after"; echo "after: $?"
```

On the tested AArch64 macOS build, the complete assembly diff removes just this instruction
from `add_zero`:

```diff
-    add w0, w0, #0
```

`add_zero` goes from five instructions to four. Both executables report:

```text
before: 0
after: 0
```

The change removes four bytes of instructions from one function. Alignment and linking can change
the size of the executable, and the tutorial measures no speed. `-Oeq-scalar` checks the EvoIR
rewrite chain only. It does not prove C lowering or machine-code emission; the
[proof-required path](https://github.com/onehr/evocc/blob/main/spec/verification.md) checks those
stages for its Core profile.

When you finish, remove the temporary directory `$out`. Generated files do not belong in Git.

## 5. Add a rule

A printed digest is frozen, so a new rule is a new registry revision. This example adds
`p3_400_xor_self xor(?x,?x) => const_like(?x,0) when true` as `p0.scalar.v5`. The rule does not
ship. The example changes these files, and the Lean gate rewrites the receipt:

```text
 crates/evocc-eqopt/src/policy.rs         | 12 ++++++++++--
 crates/evocc-eqopt/src/registry_table.rs | 18 ++++++++++--------
 crates/evocc-proofcheck/src/lib.rs       |  4 ++++
 crates/evocc-proofcheck/src/registry.rs  |  9 +++++++++
 lean/EvoIR/Proofs/Rules.lean             |  3 +++
 lean/EvoIR/Registry.lean                 | 21 ++++++++++++++-------
 lean/EvoIR/Rewrite/Rules.lean            |  6 +++++-
 spec/evoir.md                            |  9 +++++++++
 spec/pins.json                           |  2 +-
 tests/contracts/lean-p0-receipt.json     | 36 +++++++++++++++++++++++++++---------
 10 files changed, 92 insertions(+), 28 deletions(-)
```

Print the block of the new revision in section 11.6 of `spec/evoir.md`, with the SHA-256 of the
blocks of `p0.scalar.v1` to `p0.scalar.v5`, concatenated:

```text
p3_400_xor_self xor(?x,?x) => const_like(?x,0) when true
```

Write the producer's table, the Lean registry and the pin from the block. The tools take the widest
printed revision:

```sh
python3 tools/registry_to_rust.py
python3 tools/lean/registry_to_lean.py
python3 tools/check-spec-pins.py --update
```

The compiler and the tests stop until the edits by hand exist:

| Stop | Edit |
|---|---|
| The assertion `RegistryCeiling::ALL.len() == REGISTRIES.len()` does not compile | The variant `V5` of `RegistryCeiling` in `crates/evocc-eqopt/src/policy.rs` |
| `the_default_ceiling_is_the_widest_p0_registry` fails | `RegistryCeiling::DEFAULT` names `V5` |
| `match` in `Registry::tables` is not exhaustive; `the_checker_admits_each_registry_the_specification_prints` fails | In `crates/evocc-proofcheck`: the variant of `Registry`, its table with the row, `REGISTRY_V5_SHA256` and its arm in `admitted` |
| `p0Covered_registry` is not `rfl` | The `p0Covered` line in `lean/EvoIR/Rewrite/Rules.lean` |
| `Tests.lean` rejects `p0.scalar.v3` | A clause for `p0.scalar.v3` in `registryRules` of the same file |

The proof is one theorem in `lean/EvoIR/Proofs/Rules.lean`:

```lean
theorem sound_p3_400_xor_self : RuleCovered rule_p3_400_xor_self := by
  rule_one rule_p3_400_xor_self var "x"
```

`tools/gate-lean.sh` passes with 63 rule theorems, one more than before.

Compile `int f(int x) { return x ^ x; }` as in section 4. The producer names the rule, and the
checker accepts the certificate:

```text
registry p0.scalar.v5 b761b0bb42959f461b1febf2f99d14e7c11ebfbe2a25257bd67c94b965f9dce3
rewrite 2 p3_400_xor_self c1 c2 c1 node:n0 node:n1 bind ?x:c0
```

```diff
-    %v1 = xor.bits<32> %v0, %v0
+    %v1 = const.bits<32> 0
```

`evo-proofcheck` exits with 0 on this certificate. It exits with 3 when the registry line names `p0.scalar.v4`, which does not hold the rule.

A rule with a new kind of side condition or a new builder also needs code in
`tools/lean/registry_to_lean.py` (the decoder), `lean/EvoIR/Rule.lean` (the meaning),
`crates/evocc-eqopt/src/registry.rs` (the producer's matcher) and
`crates/evocc-proofcheck/src/rules.rs` (the checker). The checker does not read the producer's
table.

`eqsat_census.py`, `eqsat_chain.py`, `eqsat_completion.py`, `eqsat_manifest.py`, `eqsat_native.py`
and `eqsat_steady.py` in `tools/ladder/` accept only `p0.scalar.v4` as the default policy of a run.
Update them before you measure a new default ceiling.
