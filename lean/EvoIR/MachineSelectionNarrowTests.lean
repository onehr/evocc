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

end EvoIR.Core.Symbolic.MachineSelection.NarrowTests
