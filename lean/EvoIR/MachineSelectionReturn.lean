import EvoIR.MachineSelectionSourceSpan
import EvoIR.MachineSelectionNormal
import EvoIR.MachineSelectionConditional
import EvoIR.MachineCorrespondence
import EvoIR.Core.OpenCheckpoint

/-!
Check an actual scalar return boundary. The checker reads both terminators,
the source binding and the machine register. The equality proof concerns the
computed expressions, not sampled arguments. This is the top-level scalar
return leaf; suspended callers and returned memory tokens are separate leaves.
-/
namespace EvoIR.Core.Symbolic.MachineSelection

/-- The register `raw` that a function of result type `type` returns for the IR value `bits`. The
register of a narrow result holds the value in its low `type.resultBits` bits, and AAPCS64 leaves
the bits above open. The register of a wide result is the zero extension. -/
def ReturnedRaw (type : Source.IntType) {w : Nat} (bits : BitVec w) (raw : BitVec 64) : Prop :=
  if type.width < 32 then raw.setWidth type.resultBits = bits.setWidth type.resultBits
  else raw = bits.setWidth 64

/-- The observation of a returned register is the number of the IR value. -/
theorem returned_raw_nat (type : Source.IntType) {w : Nat} (bits : BitVec w) (raw : BitVec 64)
    (typed : w = type.width) (returned : ReturnedRaw type bits raw) :
    (raw.setWidth type.resultBits).toNat = bits.toNat := by
  subst typed
  unfold ReturnedRaw at returned
  by_cases narrow : type.width < 32
  · rw [if_pos narrow] at returned
    have fits : type.width ≤ type.resultBits := by
      cases type <;> simp [Source.IntType.resultBits, Source.IntType.width]
    rw [returned]
    exact BitVec.toNat_setWidth_of_le (b := bits) fits
  · rw [if_neg narrow] at returned
    have wide : type.resultBits = type.width := by
      cases type <;> simp_all [Source.IntType.resultBits, Source.IntType.width]
    have bounded : type.width ≤ 64 := by cases type <;> simp [Source.IntType.width]
    rw [returned, wide, BitVec.setWidth_setWidth_of_le bits bounded, BitVec.setWidth_eq]

/-- The register `target` holds the IR word `source` in its low `source.1` bits; the bits above are
open. The exact zero extension is tried first. -/
def lowBitsUnder {Γ : Var → Nat} (checks : List (Guard Γ)) (source : Word Γ)
    (target : WordExpr Γ) :
    Option (PLift (∀ σ, guards σ checks = .ok () →
      (target.denote σ).setWidth source.1 = denoteTerm σ source.2)) :=
  match checkWordUnder checks source target with
  | some equal =>
    if bounded : source.1 ≤ 64 then
      some ⟨fun σ passed => by
        rw [equal.down σ passed, BitVec.setWidth_setWidth_of_le _ bounded, BitVec.setWidth_eq]⟩
    else none
  | none => do
    let quoted ← wordDiagram target
    let low ← checkTermUnder checks (view source.1 quoted.val) source.2
    return ⟨fun σ passed => by
      rw [← quoted.property σ, ← view_sound σ source.1 quoted.val]
      exact low.down σ passed⟩

/-- The register `target` is the register that a function of result type `type` returns for the
IR word `word`: `ReturnedRaw`. The IR word of a `_Bool` has one bit, and its register has the byte
0 or 1. -/
def returnedRawUnder {Γ : Var → Nat} (checks : List (Guard Γ)) (type : Source.IntType)
    (word : Word Γ) (target : WordExpr Γ) :
    Option (PLift (∀ σ, guards σ checks = .ok () →
      ReturnedRaw type (denoteTerm σ word.2) (target.denote σ))) :=
  if narrow : type.width < 32 then do
    let low ← lowBitsUnder checks ⟨type.resultBits, simplifyCast .zext type.resultBits word.2⟩ target
    return ⟨fun σ passed => by
      have known := low.down σ passed
      dsimp only at known
      rw [simplify_cast_sound] at known
      rw [ReturnedRaw, if_pos narrow]
      exact known⟩
  else do
    let equal ← checkWordUnder checks word target
    return ⟨fun σ passed => by
      rw [ReturnedRaw, if_neg narrow]
      exact equal.down σ passed⟩

def ScalarReturnUnderDiagram {Γ : Var → Nat} (source : IR.Program) (target : EvoIR.Machine.Program)
    (sf : IR.Function) (sb : IR.Block) (scope : Scope Γ)
    (tf : EvoIR.Machine.Function) (tb : EvoIR.Machine.Block) (bank : Bank Γ) (type : Source.IntType)
    (checks : List (Guard Γ)) : Prop :=
  ∀ σ ρ owner nextFrame incoming memory,
    guards σ checks = .ok () →
    EvoIR.Machine.SelectionRefines source target type
      (sourceState σ ρ sf sb sb.instructions.length scope owner nextFrame [])
      (machineState σ tf tb tb.insts.length bank owner nextFrame incoming [] memory)

/-- Returning from both actual machines is a closed semantic leaf. It can be
inserted into any productive checkpoint table without adding an open edge. -/
def scalarReturnUnder {Γ : Var → Nat} (source : IR.Program) (target : EvoIR.Machine.Program)
    (sf : IR.Function) (sb : IR.Block) (scope : Scope Γ)
    (tf : EvoIR.Machine.Function) (tb : EvoIR.Machine.Block) (bank : Bank Γ) (type : Source.IntType)
    (checks : List (Guard Γ)) :
    Option (PLift (ScalarReturnUnderDiagram source target sf sb scope tf tb bank type checks)) := do
  if sourceFunction : source.functions.find? (·.name == sf.name) = some sf then
    if sourceBlock : sf.blocks.find? (·.name == sb.name) = some sb then
      if targetFunction : target.functions.find? (·.name == tf.name) = some tf then
        if targetBlock : tf.blocks.find? (·.id == tb.id) = some tb then
          if returns : sf.returns = [.bits type.width] then
            match sourceReturn : sb.terminator, targetReturn : tb.term with
            | .return [id], .ret [reg] => do
              let word : {word // scope.word id = some word} ←
                match found : scope.word id with
                | none => none
                | some word => some ⟨word, found⟩
              if typed : word.val.1 = type.width then
                let machine ← wordOperand bank reg
                let returned ← returnedRawUnder checks type word.val machine.val
                return ⟨by
                  intro σ ρ owner nextFrame incoming memory passed
                  let bits := denoteTerm σ word.val.2
                  let s := sourceState σ ρ sf sb sb.instructions.length scope owner nextFrame []
                  let t := machineState σ tf tb tb.insts.length bank owner nextFrame incoming [] memory
                  let ss : IR.State := {s with control := .halted (.ok [.bits word.val.1 bits])}
                  let tt : EvoIR.Machine.State :=
                    {t with control := .halted (.ok [.int (machine.val.denote σ)]), memory := memory.endFrame owner}
                  have sourceRead := word_lookup_sound σ ρ scope id word.val word.property
                  have sourceStep : IR.step source s = some ss := by
                    simp [s, ss, sourceState, IR.step, IR.execute, sourceFunction, sourceBlock,
                      sourceReturn, sourceRead, Word.denote, IR.Value.type, returns, typed,
                      bits, Bind.bind, Except.bind, Pure.pure, Except.pure]
                  have targetRead : EvoIR.Machine.read (bankDenote σ bank) reg = .ok (.int (machine.val.denote σ)) := by
                    have read := word_operand_value bank reg machine.val machine.property σ
                    cases actual : EvoIR.Machine.readSlot (bankDenote σ bank) reg with
                    | none =>
                      simp [EvoIR.Machine.operandValue, EvoIR.Machine.readOperand, actual,
                        Bind.bind, Except.bind] at read
                    | some slot =>
                      cases slot <;>
                        simpa [EvoIR.Machine.operandValue, EvoIR.Machine.readOperand,
                          EvoIR.Machine.read, actual, Bind.bind, Except.bind,
                          Pure.pure, Except.pure] using read
                  have executed := EvoIR.Machine.execute_ret_noCaller .ssa target t
                    ⟨tf.name, tb.id, tb.insts.length, bankDenote σ bank, owner, incoming⟩
                    tf tb [reg] [.int (machine.val.denote σ)] targetFunction targetBlock
                    (List.getElem?_eq_none (Nat.le_refl _)) rfl targetReturn
                    (by simp [targetRead, Bind.bind, Except.bind, Pure.pure, Except.pure]) rfl
                  have targetStep : EvoIR.Machine.step .ssa target t = some tt := by
                    change some (match EvoIR.Machine.execute .ssa target t
                        ⟨tf.name, tb.id, tb.insts.length, bankDenote σ bank, owner, incoming⟩ with
                      | .ok state => state
                      | .error fault => {t with control := .halted (.error fault)}) = some tt
                    rw [executed]
                    rfl
                  apply Transition.refines_of_terminals (.next sourceStep (.refl _))
                    (.next targetStep (.refl _)) rfl rfl
                    (o := Observation.returned type bits.toNat)
                  · simp [observeTarget, ss, typed, bits]
                  · simp only [EvoIR.Machine.observe, tt]
                    exact congrArg (fun n => some (Observation.returned type n))
                      (returned_raw_nat type bits _ typed (returned.down σ passed))⟩
              else none
            | _, _ => none
          else none
        else none
      else none
    else none
  else none

def ScalarReturnDiagram {Γ : Var → Nat} (source : IR.Program) (target : EvoIR.Machine.Program)
    (sf : IR.Function) (sb : IR.Block) (scope : Scope Γ)
    (tf : EvoIR.Machine.Function) (tb : EvoIR.Machine.Block) (bank : Bank Γ) (type : Source.IntType) : Prop :=
  ∀ σ ρ owner nextFrame incoming memory,
    EvoIR.Machine.SelectionRefines source target type
      (sourceState σ ρ sf sb sb.instructions.length scope owner nextFrame [])
      (machineState σ tf tb tb.insts.length bank owner nextFrame incoming [] memory)

/-- Empty-trace compatibility for callers which need no guard premise. -/
def scalarReturn {Γ : Var → Nat} (source : IR.Program) (target : EvoIR.Machine.Program)
    (sf : IR.Function) (sb : IR.Block) (scope : Scope Γ)
    (tf : EvoIR.Machine.Function) (tb : EvoIR.Machine.Block) (bank : Bank Γ) (type : Source.IntType) :
    Option (PLift (ScalarReturnDiagram source target sf sb scope tf tb bank type)) := do
  let checked ← scalarReturnUnder source target sf sb scope tf tb bank type []
  return ⟨by intro σ ρ owner nextFrame incoming memory
             exact checked.down σ ρ owner nextFrame incoming memory rfl⟩

end EvoIR.Core.Symbolic.MachineSelection
