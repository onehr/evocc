import EvoIR.MachineSelectionTokens
import EvoIR.MachineSelectionEdges
import EvoIR.Core.FreshReturn

/-!
Fresh unknown call results preserve all suspended caller inputs. The source
token environment is extended, not overwritten: old memory tokens remain
the exact values saved in the actual activation. Machine result registers
are rebound by the actual normalization and duplicate/arity checks.
-/
namespace EvoIR.Core.Symbolic.MachineSelection

mutual
def WordExpr.renameInputs (name : Var → Var) : WordExpr inputWidths → WordExpr inputWidths
  | .input ⟨n, term⟩ => .input ⟨n, term.renameInputs name⟩
  | .literal bits => .literal bits
  | .binary op width lhs rhs => .binary op width (lhs.renameInputs name) (rhs.renameInputs name)
  | .wide op lhs rhs => .wide op (lhs.renameInputs name) (rhs.renameInputs name)
  | .extend op input => .extend op (input.renameInputs name)
  | .bfx signed width input lsb bits => .bfx signed width (input.renameInputs name) lsb bits
  | .cset flags cond => .cset (flags.renameInputs name) cond
  | .csel flags cond width yes no =>
    .csel (flags.renameInputs name) cond width (yes.renameInputs name) (no.renameInputs name)
  | .normalize regClass input => .normalize regClass (input.renameInputs name)

def FlagExpr.renameInputs (name : Var → Var) : FlagExpr inputWidths → FlagExpr inputWidths
  | .comparison width lhs rhs => .comparison width (lhs.renameInputs name) (rhs.renameInputs name)
  | .arithmetic op width lhs rhs => .arithmetic op width (lhs.renameInputs name) (rhs.renameInputs name)
  | .logical width input => .logical width (input.renameInputs name)
end

mutual
theorem WordExpr.rename_inputs_sound (name : Var → Var) (σ : Subst inputWidths)
    (word : WordExpr inputWidths) :
    (word.renameInputs name).denote σ = word.denote (fun v => σ (name v)) := by
  cases word with
  | input word => cases word; simp only [WordExpr.renameInputs, WordExpr.denote, Term.rename_inputs_sound]
  | literal => rfl
  | binary op width lhs rhs | wide op lhs rhs =>
    simp only [WordExpr.renameInputs, WordExpr.denote, WordExpr.rename_inputs_sound name σ lhs,
      WordExpr.rename_inputs_sound name σ rhs]
  | extend op input | bfx signed width input lsb bits | normalize regClass input =>
    simp only [WordExpr.renameInputs, WordExpr.denote, WordExpr.rename_inputs_sound name σ input]
  | cset flags cond => simp only [WordExpr.renameInputs, WordExpr.denote, FlagExpr.rename_inputs_sound name σ flags]
  | csel flags cond width yes no =>
    simp only [WordExpr.renameInputs, WordExpr.denote, FlagExpr.rename_inputs_sound name σ flags,
      WordExpr.rename_inputs_sound name σ yes, WordExpr.rename_inputs_sound name σ no]

theorem FlagExpr.rename_inputs_sound (name : Var → Var) (σ : Subst inputWidths)
    (flags : FlagExpr inputWidths) :
    (flags.renameInputs name).denote σ = flags.denote (fun v => σ (name v)) := by
  cases flags with
  | comparison width lhs rhs | arithmetic op width lhs rhs =>
    simp only [FlagExpr.renameInputs, FlagExpr.denote, WordExpr.rename_inputs_sound name σ lhs,
      WordExpr.rename_inputs_sound name σ rhs]
  | logical width input =>
    simp only [FlagExpr.renameInputs, FlagExpr.denote, WordExpr.rename_inputs_sound name σ input]
end

def Bank.forReturn (bank : Bank inputWidths) : Bank inputWidths :=
  bank.map fun (id, slot) => (id, match slot with
    | .word word => .word (word.renameInputs returnName)
    | .flags flags => .flags (flags.renameInputs returnName))

theorem bank_for_return (σ : Subst inputWidths) (value : Source.Value) (bank : Bank inputWidths) :
    bankDenote (returnSubst σ value) bank.forReturn = bankDenote σ bank := by
  have old : (fun v => returnSubst σ value (returnName v)) = σ := by
    funext v
    exact return_subst_old σ value v
  simp only [Bank.forReturn, bankDenote, List.map_map, Function.comp_def]
  apply List.map_congr_left
  rintro ⟨id, slot⟩ member
  cases slot <;> simp only [BankSlot.denote, WordExpr.rename_inputs_sound,
    FlagExpr.rename_inputs_sound, old] <;> rfl

/-- The IR word of a call result, over the fresh variable that holds the register `raw` of the
callee. A narrow result is the low bits of the register; a wide one is the zero extension. -/
def resultWord (type : Source.IntType) : CWord inputWidths :=
  if type.width < 32 then ⟨type, .cast .trunc type.width (.var (inputName 0) 64 rfl)⟩
  else inputWord type 0

/-- The word that the machine result register takes: the register `raw`. -/
def freshWord (type : Source.IntType) : WordExpr inputWidths :=
  if type.width < 32 then .input ⟨64, .var (inputName 0) 64 rfl⟩ else .input (inputWord type 0).word

def resumeSlots (tokenCount : Nat) (type : Source.IntType) : List (Slot inputWidths) :=
  [.word (resultWord type).word, .opaque tokenCount, .opaque (tokenCount+1)]

/-- The fresh variable of a call result holds the register that the callee returned. -/
def returnRaw (σ : Subst inputWidths) (raw : BitVec 64) : Subst inputWidths :=
  returnSubst σ ⟨.ulongLong, raw⟩

theorem return_raw_fresh (σ : Subst inputWidths) (raw : BitVec 64) :
    returnRaw σ raw (inputName 0) = raw := by
  simp [returnRaw, returnSubst, inputName]
  exact BitVec.setWidth_eq raw

theorem result_word_value (σ : Subst inputWidths) (type : Source.IntType) (value : Source.Value)
    (raw : BitVec 64) (typed : value.type = type) (related : ReturnedRaw type value.bits raw) :
    (resultWord type).denote (returnRaw σ raw) = value := by
  subst typed
  rcases value with ⟨valueType, bits⟩
  by_cases narrow : valueType.width < 32
  · have hw : resultWord valueType =
        ⟨valueType, .cast .trunc valueType.width (.var (inputName 0) 64 rfl)⟩ := by
      simp only [resultWord, if_pos narrow]
    simp only [ReturnedRaw, if_pos narrow] at related
    have fits : valueType.width ≤ valueType.resultBits := by
      cases valueType <;> simp [Source.IntType.resultBits, Source.IntType.width]
    have low : raw.setWidth valueType.width = bits := by
      have same := congrArg (fun x : BitVec valueType.resultBits => x.setWidth valueType.width) related
      simpa only [BitVec.setWidth_setWidth_of_le _ fits, BitVec.setWidth_eq] using same
    rw [hw]
    simp only [CWord.denote, denoteTerm, denoteOp, return_raw_fresh, BitVec.truncate_eq_setWidth, low]
  · simp only [ReturnedRaw, if_neg narrow] at related
    subst related
    have hw : resultWord valueType = inputWord valueType 0 := by simp only [resultWord, if_neg narrow]
    rw [hw]
    exact input_word_value (returnRaw σ (bits.setWidth 64)) 0 ⟨valueType, bits⟩
      (by rw [return_raw_fresh])

theorem fresh_word_value (σ : Subst inputWidths) (type : Source.IntType) (value : Source.Value)
    (raw : BitVec 64) (typed : value.type = type) (related : ReturnedRaw type value.bits raw) :
    (freshWord type).denote (returnRaw σ raw) = raw := by
  by_cases narrow : type.width < 32
  · have hf : freshWord type = .input ⟨64, .var (inputName 0) 64 rfl⟩ := by
      simp only [freshWord, if_pos narrow]
    rw [hf]
    simp only [WordExpr.denote, denoteTerm, return_raw_fresh, BitVec.setWidth_eq]
  · have fresh := result_word_value σ type value raw typed related
    have hw : resultWord type = inputWord type 0 := by simp only [resultWord, if_neg narrow]
    rw [hw] at fresh
    simp only [ReturnedRaw, if_neg narrow] at related
    have hf : freshWord type = .input (inputWord type 0).word := by
      simp only [freshWord, if_neg narrow]
    rw [hf]
    exact (congrArg (fun result : Source.Value => result.bits.setWidth 64) fresh).trans related.symm

private theorem resume_slots_denote (σ : Subst inputWidths) (value : Source.Value) (raw : BitVec 64)
    (type : Source.IntType) (typed : value.type = type) (related : ReturnedRaw type value.bits raw)
    (values : List IR.Value) (memory : IR.Memory) :
    (resumeSlots values.length type).map
        (Slot.denote (returnRaw σ raw) (privateToken (values ++ [.memory memory, .world]))) =
      [sourceValueIR value, .memory memory, .world] := by
  have fresh := result_word_value σ type value raw typed related
  have word := congrArg sourceValueIR fresh
  have memoryToken : privateToken (values ++ [.memory memory, .world]) values.length = .memory memory := by
    simpa only [Nat.add_zero, privateToken, List.getElem?_cons_zero, Option.getD_some] using
      private_token_new values [.memory memory, .world] 0
  have worldToken : privateToken (values ++ [.memory memory, .world]) (values.length+1) = .world := by
    simpa only [privateToken, List.getElem?_cons_succ, List.getElem?_cons_zero, Option.getD_some] using
      private_token_new values [.memory memory, .world] 1
  simpa only [resumeSlots, List.map_cons, List.map_nil, Slot.denote,
    memoryToken, worldToken, Word.denote, CWord.word, CWord.denote, sourceValueIR] using
    congrArg (fun returned => [returned, IR.Value.memory memory, IR.Value.world]) word

/-- The bindings of a call result in the caller. The callee returns the register `raw` for the
IR value `value`. The fresh variable holds `raw`, and the IR slot of the result is `resultWord`. -/
structure ResumeBindings (types : List IR.Ty) (oldScope : Scope inputWidths) (oldBank : Bank inputWidths)
    (sourceResults : List IR.Binding) (targetResults : List EvoIR.Machine.VReg)
    (type : Source.IntType) where
  scope : Scope inputWidths
  bank : Bank inputWidths
  targetArity : targetResults.length = 1
  sound : ∀ σ value raw, value.type = type → ReturnedRaw type value.bits raw →
    ∀ values : List IR.Value, values.map IR.Value.type = types → ∀ memory,
      IR.appendResults (oldScope.denote σ (privateToken values)) sourceResults
          [sourceValueIR value, .memory memory, .world] =
        .ok (scope.denote (returnRaw σ raw) (privateToken (values ++ [.memory memory, .world]))) ∧
      EvoIR.Machine.bind (bankDenote σ oldBank) targetResults [.int raw] =
        .ok (bankDenote (returnRaw σ raw) bank)

def resumeBindings (types : List IR.Ty) (scope : Scope inputWidths) (bank : Bank inputWidths)
    (sourceResults : List IR.Binding) (targetResults : List EvoIR.Machine.VReg)
    (type : Source.IntType) : Option (ResumeBindings types scope bank sourceResults targetResults type) := do
  if bounded : scope.inBank types.length = true then
    let nextScope : {next // scope.forReturn.appendPrivate (types ++ [.memory, .world])
        sourceResults (resumeSlots types.length type) = some next} ←
      match bound : scope.forReturn.appendPrivate (types ++ [.memory, .world]) sourceResults
          (resumeSlots types.length type) with
      | none => none
      | some next => some ⟨next, bound⟩
    if arity : targetResults.length = 1 then
      if unique : (targetResults.map EvoIR.Machine.VReg.id).eraseDups.length = targetResults.length then
        let nextBank := bindWordValues bank.forReturn (targetResults.zip [freshWord type])
        return {
          scope := nextScope.val, bank := nextBank
          targetArity := arity
          sound := by
            intro σ value raw typed related values valueTypes memory
            have length : values.length = types.length := by
              have same := congrArg List.length valueTypes
              simpa only [List.length_map] using same
            have sourceBinding := append_private_sound (returnRaw σ raw)
              (values ++ [.memory memory, .world]) scope.forReturn nextScope.val
              (types ++ [.memory, .world]) sourceResults (resumeSlots types.length type)
              (by simp only [List.map_append, valueTypes, List.map_cons, List.map_nil, IR.Value.type])
              nextScope.property
            have oldSource : scope.forReturn.denote (returnRaw σ raw)
                (privateToken (values ++ [.memory memory, .world])) = scope.denote σ (privateToken values) := by
              rw [returnRaw, scope_for_return]
              exact scope_private_extension σ scope values [.memory memory, .world] (by simpa only [length] using bounded)
            have slots := resume_slots_denote σ value raw type typed related values memory
            rw [length] at slots
            rw [oldSource, slots] at sourceBinding
            refine ⟨sourceBinding, ?_⟩
            rw [EvoIR.Machine.bind_exact _ targetResults _ (by simpa using arity) unique]
            rw [bind_word_values_denote, returnRaw, bank_for_return]
            apply congrArg Except.ok
            apply congrArg (EvoIR.Machine.bindValues (bankDenote σ bank))
            have resultValues : [EvoIR.Machine.Value.int raw] =
                [freshWord type].map (fun word =>
                  EvoIR.Machine.Value.int (word.denote (returnRaw σ raw))) := by
              simp only [List.map_cons, List.map_nil, fresh_word_value σ type value raw typed related]
            rw [resultValues, List.zip_map_right]
            rfl }
      else none
    else none
  else none

end EvoIR.Core.Symbolic.MachineSelection
