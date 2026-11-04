import EvoIR.MachineSelectionTokenCFG
import EvoIR.MachineSelectionFunction

/-!
The function record keeps its open return boundary. A caller can instantiate
it at a real suspended frame without assuming that the continuation is sound.
The public entry wrapper closes that boundary only for the empty call stack.
-/
namespace EvoIR.Core.Symbolic.MachineSelection

def tokenTable (sf : IR.Function) (tf : EvoIR.Machine.Function)
    (proposal : List (String × Nat))
    (known : Option EvoIR.Machine.WidthFacts.Known := none) : Option (List (TokenCutpoint sf tf)) :=
  proposal.mapM fun (label, id) => tokenCutpoint sf tf label id known

structure CheckedTokenFunction (source : IR.Program) (target : EvoIR.Machine.Program)
    (entry : String) (type : Source.IntType) where
  sourceFunction : IR.Function
  targetFunction : EvoIR.Machine.Function
  sourceFound : source.functions.find? (·.name == entry) = some sourceFunction
  targetFound : target.functions.find? (·.name == entry) = some targetFunction
  table : List (TokenCutpoint sourceFunction targetFunction)
  first : TokenCutpoint sourceFunction targetFunction
  member : first ∈ table
  body : CheckedTokenCFG source target sourceFunction targetFunction type table
  /-- A parameter of the entry below 32 bits is a raw register: `entryBounds`. -/
  rawEntry : first.bounds = entryBounds first.widths
  signature : sourceFunction.parameters =
    tokenInputTypes (cutpointValueWords first.widths first.bounds)
  sourceEntry : ∀ σ memory owner,
    IR.enter sourceFunction
      (tokenInputValues σ (cutpointValueWords first.widths first.bounds) memory) owner =
      .ok ⟨sourceFunction.name, first.sourceBlock.name, 0,
        first.scope.denote σ (tokenEnvironment memory), owner⟩
  targetEntry : ∀ σ owner,
    EvoIR.Machine.enter targetFunction (machineInputs σ (cutpointRegisterWords first.bounds)) owner =
      .ok ⟨targetFunction.name, first.targetBlock.id, 0, bankDenote σ first.bank,
        owner, machineInputs σ (cutpointRegisterWords first.bounds)⟩

/-- One attempt. With `hinted` the parameters take the bounds of the width facts of the MIR. The
entry takes `entryBounds` in both. An attempt whose bounds are the bounds of the attempt without
hints is refused, because that attempt has already run. -/
def tokenFunctionAttempt (source : IR.Program) (target : EvoIR.Machine.Program)
    (entry : String) (type : Source.IntType) (proposal : List (String × Nat))
    (buildBody : (sf : IR.Function) → (tf : EvoIR.Machine.Function) →
      (table : List (TokenCutpoint sf tf)) →
      Option (CheckedTokenCFG source target sf tf type table)) (hinted : Bool) :
    Option (CheckedTokenFunction source target entry type) := do
  let sf : {f // source.functions.find? (·.name == entry) = some f} ←
    match found : source.functions.find? (·.name == entry) with
    | none => none
    | some f => some ⟨f, found⟩
  let tf : {f // target.functions.find? (·.name == entry) = some f} ←
    match found : target.functions.find? (·.name == entry) with
    | none => none
    | some f => some ⟨f, found⟩
  let table ← tokenTable sf.val tf.val proposal
    (if hinted then some (EvoIR.Machine.WidthFacts.knownBits tf.val) else none)
  if hinted then
    let base ← tokenTable sf.val tf.val proposal
    if table.map (·.bounds) == base.map (·.bounds) then none
  let body ← buildBody sf.val tf.val table
  let first : {point // table.find? (fun point =>
      decide (sf.val.blocks.head? = some point.sourceBlock) && point.targetBlock.id == 0) = some point} ←
    match found : table.find? (fun point =>
        decide (sf.val.blocks.head? = some point.sourceBlock) && point.targetBlock.id == 0) with
    | none => none
    | some point => some ⟨point, found⟩
  if signature : sf.val.parameters =
      tokenInputTypes (cutpointValueWords first.val.widths first.val.bounds) then
    if blockTypes : first.val.sourceBlock.parameters.map IR.Binding.type = sf.val.parameters then
      if slots : first.val.slots =
          tokenInputSlots (cutpointValueWords first.val.widths first.val.bounds) then
       if rawEntry : first.val.bounds = entryBounds first.val.widths then
        have shape : sf.val.blocks.head? = some first.val.sourceBlock ∧ first.val.targetBlock.id = 0 := by
          simpa only [Bool.and_eq_true, decide_eq_true_eq, beq_iff_eq] using List.find?_some first.property
        return {
          sourceFunction := sf.val, targetFunction := tf.val
          sourceFound := sf.property, targetFound := tf.property
          table, first := first.val, member := List.mem_of_find?_eq_some first.property
          body, rawEntry, signature
          sourceEntry := by
            intro σ memory owner
            have binding := first.val.sourceBinding σ memory
            rw [slots, token_input_denote] at binding
            have types := (token_input_types σ (cutpointValueWords first.val.widths first.val.bounds)
              memory).trans signature.symm
            simp [IR.enter, types, shape.1, blockTypes, binding,
              Bind.bind, Except.bind, Pure.pure, Except.pure]
          targetEntry := by
            intro σ owner
            have found : tf.val.blocks.find? (·.id == 0) = some first.val.targetBlock := by
              simpa only [shape.2] using first.val.targetFound
            have binding := first.val.targetBinding σ
            simp [EvoIR.Machine.enter, found, binding,
              Bind.bind, Except.bind, Pure.pure, Except.pure] }
       else none
      else none
    else none
  else none

/-- The relation of the exact zero extension first, as before. A function that it refuses
gets a second attempt with the bounds of the width facts. -/
def tokenFunctionUsing (source : IR.Program) (target : EvoIR.Machine.Program)
    (entry : String) (type : Source.IntType) (proposal : List (String × Nat))
    (buildBody : (sf : IR.Function) → (tf : EvoIR.Machine.Function) →
      (table : List (TokenCutpoint sf tf)) →
      Option (CheckedTokenCFG source target sf tf type table)) :
    Option (CheckedTokenFunction source target entry type) :=
  match tokenFunctionAttempt source target entry type proposal buildBody false with
  | some function => some function
  | none => tokenFunctionAttempt source target entry type proposal buildBody true

def tokenFunction (source : IR.Program) (target : EvoIR.Machine.Program)
    (entry : String) (type : Source.IntType) (proposal : List (String × Nat)) :
    Option (CheckedTokenFunction source target entry type) :=
  tokenFunctionUsing source target entry type proposal
    (fun sf tf table => tokenCFG source target sf tf type table)

theorem token_return_boundary_refines (source : IR.Program) (target : EvoIR.Machine.Program)
    (type : Source.IntType) (owner : Nat)
    (s : IR.State) (t : EvoIR.Machine.State)
    (boundary : TokenReturnBoundary type owner [] [] s t) :
    EvoIR.Machine.SelectionRefines source target type s t := by
  obtain ⟨σ, word, memory, nextFrame, raw, typed, related, rfl, rfl⟩ := boundary
  apply Transition.refines_of_terminals (.refl _) (.refl _) rfl rfl
    (o := Observation.returned type (denoteTerm σ word.2).toNat)
  · simp [tokenSourceReturnState, cutResume, observeTarget, Word.denote, typed]
  · simp only [machineReturnState, EvoIR.Machine.observe]
    exact congrArg (fun n => some (Observation.returned type n))
      (returned_raw_nat type _ raw typed related)

structure TokenSelectionPair (source : IR.Program) (target : EvoIR.Machine.Program)
    (entry : String) (parameters : List Source.Parameter) (type : Source.IntType) : Type where
  checked : ∀ (values : List Source.Value) (args : List EvoIR.Machine.Value),
    values.map Source.Value.type = parameters.map (fun p => p.type.type) →
    EvoIR.Machine.ArgsRelated values args →
    ∃ sourceEntry targetEntry,
      IR.initial source entry (values.map sourceValueIR ++ [.memory ⟨1, []⟩, .world]) = .ok sourceEntry ∧
      EvoIR.Machine.initial target entry args = .ok targetEntry ∧
      EvoIR.Machine.SelectionRefines source target type sourceEntry targetEntry

def tokenFunctionPairUsing (source : IR.Program) (target : EvoIR.Machine.Program)
    (entry : String) (parameters : List Source.Parameter) (type : Source.IntType)
    (function : CheckedTokenFunction source target entry type) :
    Option (TokenSelectionPair source target entry parameters type) := do
  if widths : function.first.widths = parameterWidths parameters then
    return ⟨by
        intro values args typed related
        let memory : IR.Memory := ⟨1, []⟩
        have valuesWidths : values.map (fun value => value.type.width) = function.first.widths := by
          rw [widths]
          exact values_widths typed
        have canonicalInputs : (cutpointValueWords function.first.widths function.first.bounds).map
            (Word.denote (rawSubst args)) = values.map sourceValueIR := by
          rw [function.rawEntry]
          exact entry_value_words values args related _ valuesWidths
        have sourceEntered := function.sourceEntry (rawSubst args) memory 1
        simp only [tokenInputValues, canonicalInputs] at sourceEntered
        have targetInputs : machineInputs (rawSubst args)
            (cutpointRegisterWords function.first.bounds) = args := by
          rw [function.rawEntry]
          exact entry_register_words values args related _ valuesWidths
        have targetEntered := function.targetEntry (rawSubst args) 1
        rw [targetInputs] at targetEntered
        let s := sourceState (rawSubst args) (tokenEnvironment memory) function.sourceFunction
          function.first.sourceBlock 0 function.first.scope 1 2 []
        let t := machineState (rawSubst args) function.targetFunction function.first.targetBlock 0
          function.first.bank 1 2 args [] memory
        refine ⟨s, t, ?_, ?_, ?_⟩
        · simp [IR.initial, function.sourceFound, sourceEntered, memory, s, sourceState,
            Bind.bind, Except.bind, Pure.pure, Except.pure]
        · simp [EvoIR.Machine.initial, function.targetFound, targetEntered, memory, t, machineState,
            Bind.bind, Except.bind, Pure.pure, Except.pure]
        · apply (function.body.openBody 1 [] [] type s t
            ⟨function.first, function.member, rawSubst args, 2, args, memory, rfl, rfl⟩).finish
          exact token_return_boundary_refines source target type 1⟩
  else none

def tokenFunctionPair (source : IR.Program) (target : EvoIR.Machine.Program)
    (entry : String) (parameters : List Source.Parameter) (type : Source.IntType)
    (proposal : List (String × Nat)) :
    Option (TokenSelectionPair source target entry parameters type) := do
  let function ← tokenFunction source target entry type proposal
  tokenFunctionPairUsing source target entry parameters type function

end EvoIR.Core.Symbolic.MachineSelection
