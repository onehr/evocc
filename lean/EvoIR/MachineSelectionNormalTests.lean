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


-- The compiler keeps `2 & x` in a 32-bit register and EvoIR truncates it to the 8 bits of a
-- `char`. The truncation cuts nothing when a bit bound of the operands fits in 8 bits.
private def byte : Term Γ 32 := .cast .zext 32 (.cast .trunc 8 value)
private def irByte (inner : Term Γ 32) : Term Γ 64 := .cast .zext 64 (.cast .trunc 8 inner)
private def registerOf (inner : Term Γ 32) : Term Γ 64 := .cast .zext 64 inner
example : (checkTerm (irByte (.bin .and (.const 32 2) byte))
    (registerOf (.bin .and byte (.const 32 2)))).isSome = true := by decide
example : (checkTerm (irByte (.bin .or byte (.const 32 3))) (registerOf (.bin .or byte (.const 32 3)))).isSome = true := by
  decide
private def flag32 : Term Γ 32 := .cast .zext 32 bit
private def wide32 : Term Γ 32 := .cast .trunc 32 value
example : (checkTerm (irByte (.bin .and flag32 wide32)) (registerOf (.bin .and flag32 wide32))).isSome = true := by decide
-- A mask of nine bits, an `or` with a full-width operand, an `xor` with a nine-bit constant
-- and a sign extension keep their truncation.
example : (checkTerm (irByte (.bin .and (.const 32 0x1ff) wide32))
    (registerOf (.bin .and (.const 32 0x1ff) wide32))).isNone = true := by decide
example : (checkTerm (irByte (.bin .or wide32 (.const 32 1))) (registerOf (.bin .or wide32 (.const 32 1)))).isNone = true := by
  decide
example : (checkTerm (irByte (.bin .xor byte (.const 32 0x100)))
    (registerOf (.bin .xor byte (.const 32 0x100)))).isNone = true := by decide
example : (checkTerm (.cast .sext 64 (.cast .trunc 8 (.bin .and (.const 32 2) byte)))
    (.cast .sext 64 (.bin .and (.const 32 2) byte))).isNone = true := by decide
example : (dropTrips (irByte (.bin .and wide32 (.const 32 0x1ff)))) = irByte (.bin .and wide32 (.const 32 0x1ff)) := by
  decide

-- The compare of the 16-bit truncation of `x & 128` with zero is the compare of the 32-bit
-- register. A mask of 17 bits and a signed compare keep the truncation.
private def masked32 (mask : BitVec 32) : Term Γ 32 := .bin .and wide32 (.const 32 mask)
private def irCompare (op : CmpOp) (inner : Term Γ 32) : Term Γ 1 := .cmp op (.cast .trunc 16 inner) (.const 16 0)
private def registerCompare (op : CmpOp) (inner : Term Γ 32) : Term Γ 1 := .cmp op inner (.const 32 0)
example : (checkTerm (irCompare .ne (masked32 128)) (registerCompare .ne (masked32 128))).isSome = true := by decide
example : (checkTerm (irCompare .ult (masked32 128)) (registerCompare .ult (masked32 128))).isSome = true := by decide
example : (checkTerm (irCompare .ne (masked32 0x1ffff)) (registerCompare .ne (masked32 0x1ffff))).isNone = true := by
  decide
example : (checkTerm (irCompare .slt (masked32 128)) (registerCompare .slt (masked32 128))).isNone = true := by decide

end EvoIR.Core.Symbolic.MachineSelection.NormalTests
