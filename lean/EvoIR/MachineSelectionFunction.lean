import EvoIR.MachineSelectionCFG

/-!
Admission of a scalar function connects the closed CFG table to the actual
entry dispatchers and every typed argument vector. A table with no admitted
entry cannot produce a function certificate, even if its closure is vacuous.
-/
namespace EvoIR.Core.Symbolic.MachineSelection

def scalarTable (sf : IR.Function) (tf : EvoIR.Machine.Function)
    (proposal : List (String × Nat))
    (known : Option EvoIR.Machine.WidthFacts.Known := none) :
    Option (List (ScalarCutpoint sf tf)) :=
  proposal.mapM fun (label, id) => scalarCutpoint sf tf label id known

/-- One attempt. With `hinted` the parameters take the bounds of the width facts of the MIR. The
entry takes `entryBounds` in both. An attempt whose bounds are the bounds of the attempt without
hints is refused, because that attempt has already run. -/
def scalarFunctionPairWith (source : IR.Program) (target : EvoIR.Machine.Program)
    (entry : String) (parameters : List Source.Parameter) (type : Source.IntType)
    (proposal : List (String × Nat)) (hinted : Bool) :
    Option (ScalarSelectionPair source target entry parameters type) := do
  let sf : {f // source.functions.find? (·.name == entry) = some f} ←
    match found : source.functions.find? (·.name == entry) with
    | none => none
    | some f => some ⟨f, found⟩
  let tf : {f // target.functions.find? (·.name == entry) = some f} ←
    match found : target.functions.find? (·.name == entry) with
    | none => none
    | some f => some ⟨f, found⟩
  let table ← scalarTable sf.val tf.val proposal
    (if hinted then some (EvoIR.Machine.WidthFacts.knownBits tf.val) else none)
  if hinted then
    let base ← scalarTable sf.val tf.val proposal
    if table.map (·.bounds) == base.map (·.bounds) then none
  let body ← scalarCFG source target sf.val tf.val type table
  let first : {point // table.find? (fun point =>
      decide (sf.val.blocks.head? = some point.sourceBlock) && point.targetBlock.id == 0) = some point} ←
    match found : table.find? (fun point =>
        decide (sf.val.blocks.head? = some point.sourceBlock) && point.targetBlock.id == 0) with
    | none => none
    | some point => some ⟨point, found⟩
  if signature : sf.val.parameters = (parameterWidths parameters).map IR.Ty.bits then
    if blockTypes : first.val.sourceBlock.parameters.map IR.Binding.type = sf.val.parameters then
      if widths : first.val.widths = parameterWidths parameters then
       if rawEntry : first.val.bounds = entryBounds first.val.widths then
        return ⟨by
          intro values args typed related
          have valuesWidths : values.map (fun value => value.type.width) = first.val.widths := by
            rw [widths]
            exact values_widths typed
          have entryShape : sf.val.blocks.head? = some first.val.sourceBlock ∧ first.val.targetBlock.id = 0 := by
            simpa only [Bool.and_eq_true, decide_eq_true_eq, beq_iff_eq] using List.find?_some first.property
          have sourceBind := first.val.sourceBinding (rawSubst args)
          rw [rawEntry, entry_value_words values args related _ valuesWidths] at sourceBind
          have targetBind := first.val.targetBinding (rawSubst args)
          rw [rawEntry, entry_register_words values args related _ valuesWidths] at targetBind
          have sourceTypes : (values.map sourceValueIR).map IR.Value.type = sf.val.parameters := by
            rw [signature, ← values_widths typed]
            simp only [List.map_map, Function.comp_def]
            rfl
          have sourceEntered : IR.enter sf.val (values.map sourceValueIR) 1 =
              .ok ⟨sf.val.name, first.val.sourceBlock.name, 0,
                first.val.scope.denote (rawSubst args) (fun _ => .world), 1⟩ := by
            simp [IR.enter, sourceTypes, entryShape.1, blockTypes, sourceBind,
              bind, Except.bind, pure, Except.pure]
          have targetFound : tf.val.blocks.find? (·.id == 0) = some first.val.targetBlock := by
            simpa only [entryShape.2] using first.val.targetFound
          have targetEntered : EvoIR.Machine.enter tf.val args 1 =
              .ok ⟨tf.val.name, first.val.targetBlock.id, 0, bankDenote (rawSubst args) first.val.bank,
                1, args⟩ := by
            simp [EvoIR.Machine.enter, targetFound, targetBind, bind, Except.bind, pure, Except.pure]
          let s := sourceState (rawSubst args) (fun _ => .world) sf.val first.val.sourceBlock 0
            first.val.scope 1 2 []
          let t := machineState (rawSubst args) tf.val first.val.targetBlock 0 first.val.bank 1 2
            args [] ⟨1, []⟩
          refine ⟨s, t, ?_, ?_, ?_⟩
          · simp [IR.initial, sf.property, sourceEntered, s, sourceState,
              bind, Except.bind, pure, Except.pure]
          · simp [EvoIR.Machine.initial, tf.property, targetEntered, t, machineState,
              bind, Except.bind, pure, Except.pure]
          · exact body.checked s t
              ⟨first.val, List.mem_of_find?_eq_some first.property, rawSubst args, 1, 2,
                args, ⟨1, []⟩, rfl, rfl⟩⟩
       else none
      else none
    else none
  else none

/-- The relation of the exact zero extension first, as before. A function that it refuses
gets a second attempt with the bounds of the width facts. -/
def scalarFunctionPair (source : IR.Program) (target : EvoIR.Machine.Program)
    (entry : String) (parameters : List Source.Parameter) (type : Source.IntType)
    (proposal : List (String × Nat)) :
    Option (ScalarSelectionPair source target entry parameters type) :=
  match scalarFunctionPairWith source target entry parameters type proposal false with
  | some pair => some pair
  | none => scalarFunctionPairWith source target entry parameters type proposal true

end EvoIR.Core.Symbolic.MachineSelection
