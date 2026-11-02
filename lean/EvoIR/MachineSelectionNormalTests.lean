import EvoIR.MachineSelectionNormal

namespace EvoIR.Core.Symbolic.MachineSelection.NormalTests

private def Γ : Var → Nat := fun _ => 64
private def value : Term Γ 64 := .var "x" 64 rfl
private def masked (mask : BitVec 64) : Term Γ 64 := .bin .and value (.const 64 mask)
private def narrowed (width : Nat) : Term Γ 64 := .cast .zext 64 (.cast .trunc width value)

-- The observed compiler form is a 32-bit unsigned view implemented by AND.
-- The same proof must cover the empty and full views, not only that one mask.
example : (checkTerm (masked 0xffffffff) (narrowed 32)).isSome = true := by decide
example : (checkTerm (masked 0) (narrowed 0)).isSome = true := by decide
example : (checkTerm (masked 1) (narrowed 1)).isSome = true := by decide
example : (checkTerm (masked (BitVec.allOnes 64)) (narrowed 64)).isSome = true := by decide
example : (lowMaskWidth (BitVec.ofNat 1 0)).isSome = true := by decide
example : (lowMaskWidth (BitVec.ofNat 0 0)).isSome = true := by decide

-- A missing low bit, a shifted mask and a width mismatch change values.
example : (lowMaskWidth (BitVec.ofNat 64 0xfffffffd)).isNone = true := by decide
example : (checkTerm (masked 0xfffffffe) (narrowed 32)).isNone = true := by decide
example : (checkTerm (masked 0xffffffff) (narrowed 31)).isNone = true := by decide
example : (checkTerm (masked 0x100000000) (narrowed 33)).isNone = true := by decide

-- The selection swaps the constants of `1 ^ 0`, so the two orders are one term.
private def xorOf (a b : BitVec 64) : Term Γ 64 := .bin .add value (.bin .xor (.const 64 a) (.const 64 b))
example : (checkTerm (xorOf 1 0) (xorOf 0 1)).isSome = true := by decide
example : (checkTerm (xorOf 1 0) (xorOf 1 1)).isNone = true := by decide

-- The machine masks a shift count to five or six bits and EvoIR keeps its width.
-- A constant count is one value at every width. A different value stays different.
private def shiftedBy {m : Nat} (count : Term Γ m) : Term Γ 64 := .shift .ashr value count
example : (checkTerm (shiftedBy (.const 32 7)) (shiftedBy (.const 6 7))).isSome = true := by decide
example : (checkTerm (shiftedBy (.const 32 7)) (shiftedBy (.const 6 8))).isNone = true := by decide

-- A conversion of a comparison to a wider type has two spellings in a loop: the source
-- widens the `int` with a sign extension, EvoIR widens the bit. A signed value does not
-- take the second spelling.
private def bit : Term Γ 1 := .cmp .slt value (.const 64 3)
example : (Term.cast .sext 64 (Term.cast .zext 32 bit)).normalizeCasts =
    (Term.cast .zext 64 bit : Term Γ 64).normalizeCasts := by decide
private def small : Term Γ 32 := .cast .trunc 32 value
example : (Term.cast .sext 64 small).normalizeCasts ≠
    (Term.cast .zext 64 small : Term Γ 64).normalizeCasts := by decide
private def guarded (condition : Term Γ 64) : CutTree Γ Nat :=
  .checked ⟨.signedOverflow, .cmp .ne condition (.const 64 0)⟩ (.leaf 0)
example : (guarded (.cast .sext 64 (.cast .zext 32 bit))).normalizeCasts =
    (guarded (.cast .zext 64 bit)).normalizeCasts := by rfl

end EvoIR.Core.Symbolic.MachineSelection.NormalTests
