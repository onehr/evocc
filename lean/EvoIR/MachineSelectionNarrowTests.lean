import EvoIR.MachineSelectionConditional

/-! The selection tests a narrow value after it extends the register: `sxtb`
and `sxth` sign-extend to 64 bits and the 32-bit view cuts the result back,
`uxtb` and `uxth` zero-extend, and a compare reads the extended register.
EvoIR keeps the narrow width. Each refused form below has a different value
for some input. -/
namespace EvoIR.Core.Symbolic.MachineSelection.NarrowTests

private def Γ : Var → Nat := fun _ => 64
private def input (name : Var) (width : Nat) : Term Γ width :=
  .cast .trunc width (.var name 64 rfl)
private def x : Term Γ 32 := input "x" 32
private def low8 : Term Γ 8 := .cast .trunc 8 x
private def low16 : Term Γ 16 := .cast .trunc 16 x

/-! C1: the 32-bit view of a sign extension to 64 bits is the sign extension to 32 bits. -/

private def sourceWord (term : Term Γ 32) : Word Γ := ⟨32, term⟩
private def extended (op : EvoIR.Machine.ExtOp) : WordExpr Γ :=
  .normalize .gpr32 (.extend op (.input ⟨32, x⟩))

-- `sxtb w1, w0` against `sext 32 (trunc 8 x)`, and the same at 16 bits.
example : (checkWord (sourceWord (.cast .sext 32 low8)) (extended .sxtb)).isSome = true := by decide
example : (checkWord (sourceWord (.cast .sext 32 low16)) (extended .sxth)).isSome = true := by decide
-- The cut back below the original width is the cut of the original value.
example : (checkTerm (.cast .trunc 4 (.cast .sext 64 low8)) (.cast .trunc 4 low8)).isSome = true := by
  decide
example : (checkTerm (.cast .trunc 16 (.cast .sext 64 low8)) (.cast .sext 16 low8)).isSome = true := by
  decide

-- A target that sign-extends an unsigned narrow value, and the converse.
example : (checkWord (sourceWord (.cast .zext 32 low8)) (extended .sxtb)).isNone = true := by decide
example : (checkWord (sourceWord (.cast .sext 32 low8)) (extended .uxtb)).isNone = true := by decide
-- The width of the extension matters.
example : (checkWord (sourceWord (.cast .sext 32 low8)) (extended .sxth)).isNone = true := by decide
example : (checkWord (sourceWord (.cast .sext 32 low16)) (extended .sxtb)).isNone = true := by decide
-- The zero extension was accepted before and stays accepted.
example : (checkWord (sourceWord (.cast .zext 32 low8)) (extended .uxtb)).isSome = true := by decide

/-- The accepted check gives the equation for every valuation. -/
theorem signed_byte_word (σ : Subst Γ) :
    (extended .sxtb).denote σ = (denoteTerm σ (sourceWord (.cast .sext 32 low8)).2).setWidth 64 := by
  have accepted : (checkWord (sourceWord (.cast .sext 32 low8)) (extended .sxtb)).isSome = true := by
    decide
  cases found : checkWord (sourceWord (.cast .sext 32 low8)) (extended .sxtb) with
  | none => simp [found] at accepted
  | some proof => exact proof.down σ

#print axioms signed_byte_word

/-! C2: the compare of extended operands is the compare of the narrow values. -/

private def other8 : Term Γ 8 := input "y" 8
private def widened (cast : CastOp) (a : Term Γ 8) : Term Γ 32 := .cast cast 32 a
private def byteTest (op : CmpOp) : Term Γ 1 := .cmp op low8 (.const 8 0)

-- `if (c)`, `!c`, `c ? a : b` and `c && y` test the byte against zero. The machine tests
-- the extended register against zero.
example : (checkTerm (byteTest .ne) (.cmp .ne (widened .zext low8) (.const 32 0))).isSome = true := by
  decide
example : (checkTerm (byteTest .eq) (.cmp .eq (widened .zext low8) (.const 32 0))).isSome = true := by
  decide
example : (checkTerm (byteTest .ne) (.cmp .ne (widened .sext low8) (.const 32 0))).isSome = true := by
  decide
-- The extended operands of two bytes. A zero extension is not negative, so the signed
-- compare of the extended values is the unsigned compare of the bytes.
example : (checkTerm (.cmp .ult low8 other8)
    (.cmp .slt (widened .zext low8) (widened .zext other8))).isSome = true := by decide
example : (checkTerm (.cmp .ule low8 other8)
    (.cmp .ule (widened .zext low8) (widened .zext other8))).isSome = true := by decide
example : (checkTerm (.cmp .eq low8 other8)
    (.cmp .eq (widened .zext low8) (widened .zext other8))).isSome = true := by decide
example : (checkTerm (.cmp .slt low8 other8)
    (.cmp .slt (widened .sext low8) (widened .sext other8))).isSome = true := by decide
-- The constant is the zero extension of 255 and the sign extension of -1.
example : (checkTerm (.cmp .ne low8 (.const 8 255)) (.cmp .ne (widened .zext low8) (.const 32 255))).isSome
    = true := by decide
example : (checkTerm (.cmp .ne low8 (.const 8 255))
    (.cmp .ne (widened .sext low8) (.const 32 4294967295))).isSome = true := by decide

-- A constant outside the byte, the wrong predicate, a different byte, and mixed extensions
-- change the value for some input.
example : (checkTerm (byteTest .ne) (.cmp .ne (widened .zext low8) (.const 32 256))).isNone = true := by
  decide
example : (checkTerm (byteTest .ne) (.cmp .eq (widened .zext low8) (.const 32 0))).isNone = true := by
  decide
example : (checkTerm (byteTest .ne) (.cmp .ne (widened .zext other8) (.const 32 0))).isNone = true := by
  decide
example : (checkTerm (.cmp .ne low8 (.const 8 255)) (.cmp .ne (widened .sext low8) (.const 32 255))).isNone
    = true := by decide
example : (checkTerm (.cmp .ult low8 other8)
    (.cmp .ult (widened .zext low8) (widened .sext other8))).isNone = true := by decide
-- Sign extensions keep the signed order only: the unsigned compare of the extended values
-- is not the unsigned compare of the bytes, and a zero extension is not a signed compare.
example : (checkTerm (.cmp .ult low8 other8)
    (.cmp .ult (widened .sext low8) (widened .sext other8))).isNone = true := by decide
example : (checkTerm (.cmp .slt low8 other8)
    (.cmp .slt (widened .zext low8) (widened .zext other8))).isNone = true := by decide

-- The flags of `cmp w1, #0` after `uxtb w1, w0` or `sxtb w1, w0`, against the byte test.
private def extendedFlags (op : EvoIR.Machine.ExtOp) : FlagExpr Γ :=
  .comparison .w (.normalize .gpr32 (.extend op (.input ⟨32, x⟩))) (.literal 0)
example : (checkFlag (byteTest .ne) (extendedFlags .uxtb) .ne).isSome = true := by decide
example : (checkFlag (byteTest .eq) (extendedFlags .uxtb) .eq).isSome = true := by decide
example : (checkFlag (byteTest .ne) (extendedFlags .sxtb) .ne).isSome = true := by decide
-- A target that drops the `uxtb` before the compare reads the bits above the byte.
example : (checkFlag (byteTest .ne) (.comparison .w (.input ⟨32, x⟩) (.literal 0)) .ne).isNone = true := by
  decide
-- The extension of another width, and the opposite condition.
example : (checkFlag (byteTest .ne) (extendedFlags .uxth) .ne).isNone = true := by decide
example : (checkFlag (byteTest .ne) (extendedFlags .uxtb) .eq).isNone = true := by decide

/-- The accepted check gives the equation for every valuation. -/
theorem byte_test_flags (σ : Subst Γ) :
    EvoIR.Machine.condition ((extendedFlags .uxtb).denote σ) .ne =
      .ok ((denoteTerm σ (byteTest .ne)).getLsbD 0) := by
  have accepted : (checkFlag (byteTest .ne) (extendedFlags .uxtb) .ne).isSome = true := by decide
  cases found : checkFlag (byteTest .ne) (extendedFlags .uxtb) .ne with
  | none => simp [found] at accepted
  | some proof => exact proof.down σ

#print axioms byte_test_flags

/-! A closed subterm. `(_Bool)(short)32766` is a compare of two 16-bit constants in the source, and the
selection compares the 32-bit registers that hold them. In a sum with a variable the two compares
have different shapes, and only the third attempt of `checkTerm` folds them. -/

private def closedBit (width : Nat) (value : Nat) : Term Γ 32 :=
  .cast .zext 32 (.cmp .ne (.const width (BitVec.ofNat width value)) (.const width 0))

example : (checkTerm (.bin .add (closedBit 16 32766) x) (.bin .add (closedBit 32 32766) x)).isSome = true := by
  decide
example : (checkTerm (.bin .add (closedBit 16 0) x) (.bin .add (closedBit 32 0) x)).isSome = true := by
  decide
-- The folded values must agree: the compare of zero is 0 and the compare of 32766 is 1.
example : (checkTerm (.bin .add (closedBit 16 32766) x) (.bin .add (closedBit 32 0) x)).isNone = true := by
  decide
example : (checkTerm (.bin .add (closedBit 16 0) x) (.bin .add (closedBit 32 32766) x)).isNone = true := by
  decide

-- The selection compares the zero extension of the low 16 bits of `sxtb`, and EvoIR compares the 16-bit
-- sign extension of the byte. Both lift to the compare of the byte, and the second attempt of
-- `checkTerm` lifts only once.
private def signedHalf : Term Γ 32 := .cast .zext 32 (.cast .trunc 16 (.cast .sext 32 low8))

example : (checkTerm (.cmp .eq (.cast .sext 16 low8) (.const 16 0))
    (.cmp .eq signedHalf (.const 32 0))).isSome = true := by decide
example : (checkTerm (.cmp .ne (.cast .sext 16 low8) (.const 16 0))
    (.cmp .ne signedHalf (.const 32 0))).isSome = true := by decide
example : (checkTerm (.cmp .eq (.cast .sext 16 low8) (.const 16 0))
    (.cmp .ne signedHalf (.const 32 0))).isNone = true := by decide
-- Byte 255 is 255 as a zero extension and 0xffff as the half of its sign extension.
example : (checkTerm (.cmp .eq (.cast .zext 16 low8) (.const 16 255))
    (.cmp .eq signedHalf (.const 32 255))).isNone = true := by decide

end EvoIR.Core.Symbolic.MachineSelection.NarrowTests
