import EvoIR.MachineSelectionEdges
import EvoIR.MachineSelectionPair
import EvoIR.MachineWidthFacts
import EvoIR.Core.SymbolicEdge

/-!
Canonical scalar cutpoints use a fresh valuation of the actual simultaneous
edge arguments. Backedges do not retain a symbolic expression history or
facts from just one predecessor. Internal Boolean arguments retain their
one-bit type; they are not widened to a C integer parameter.

A parameter of IR width `w` has a bound `k`. Its register is `zext 64 (trunc k v)`
for a fresh 64-bit `v`. Its IR value is the low `w` bits of the register. An edge passes
the register `M` for the IR value `X` when `trunc w M = X` and, for `k < 64`,
`M = zext 64 (trunc k M)`. Then `M` is the next `v`.

`k = w` is the zero extension, which the compiler leaves for a join of masked values.
`k = 64` is the raw register, which the compiler leaves after a narrow addition.
`k < w` is a range fact. Every edge checks the bound, so no theorem depends on how it
was chosen.
-/
namespace EvoIR.Core.Symbolic.MachineSelection

def cutpointWord (width index : Nat) : Word inputWidths :=
  ⟨width, .cast .trunc width (.var (inputName index) 64 rfl)⟩

def cutpointWords (widths : List Nat) : List (Word inputWidths) :=
  widths.mapIdx fun index width => cutpointWord width index

def rebaseWords {Γ : Var → Nat} (σ : Subst Γ) (words : List (Word Γ)) : Subst inputWidths :=
  fun name => ((words[name.length]?).map fun word =>
    (denoteTerm σ word.2).setWidth 64).getD 0

theorem cutpoint_word_rebase {Γ : Var → Nat} (σ : Subst Γ)
    (words : List (Word Γ)) (index : Nat) (word : Word Γ)
    (found : words[index]? = some word) (bounded : word.1 ≤ 64) :
    (cutpointWord word.1 index).denote (rebaseWords σ words) = word.denote σ := by
  have selected : rebaseWords σ words (inputName index) =
      (denoteTerm σ word.2).setWidth 64 := by
    simp [rebaseWords, inputName, found]
  simp only [cutpointWord, Word.denote, denoteTerm, selected, denoteOp,
    BitVec.truncate_eq_setWidth]
  rw [BitVec.setWidth_setWidth_of_le _ bounded, BitVec.setWidth_eq]

theorem cutpoint_words_rebase {Γ : Var → Nat} (σ : Subst Γ)
    (words : List (Word Γ)) (bounded : ∀ word ∈ words, word.1 ≤ 64) :
    (cutpointWords (words.map Sigma.fst)).map (Word.denote (rebaseWords σ words)) =
      words.map (Word.denote σ) := by
  apply List.ext_getElem
  · simp [cutpointWords]
  · intro index leftBound rightBound
    have inside : index < words.length := by simpa using rightBound
    simpa only [List.getElem_map, cutpointWords, List.getElem_mapIdx] using
      cutpoint_word_rebase σ words index words[index]
        (List.getElem?_eq_getElem inside) (bounded _ (List.getElem_mem inside))

private def scalarEncoding : IR.Value → EvoIR.Machine.Value
  | .bits _ bits => .int (bits.setWidth 64)
  | _ => .int 0

theorem cutpoint_machine_rebase {Γ : Var → Nat} (σ : Subst Γ)
    (words : List (Word Γ)) (bounded : ∀ word ∈ words, word.1 ≤ 64) :
    machineInputs (rebaseWords σ words) (cutpointWords (words.map Sigma.fst)) =
      machineInputs σ words := by
  have equality := congrArg (List.map scalarEncoding) (cutpoint_words_rebase σ words bounded)
  simpa only [machineInputs, List.map_map, Function.comp_def, Word.denote, scalarEncoding]
    using equality

/-- The IR value of a parameter of width `width` in a register that holds `bound`
significant bits: the low `width` bits of the register `zext 64 (trunc bound v)`. -/
def cutpointValueWord (width bound index : Nat) : Word inputWidths :=
  if bound < width then
    ⟨width, .cast .zext width (.cast .trunc bound (.var (inputName index) 64 rfl))⟩
  else cutpointWord width index

def cutpointValueWords (widths bounds : List Nat) : List (Word inputWidths) :=
  (widths.zip bounds).mapIdx fun index (width, bound) => cutpointValueWord width bound index

/-- The register of a parameter that holds `bound` significant bits: `zext 64 (trunc bound v)`. -/
def cutpointRegisterWords (bounds : List Nat) : List (Word inputWidths) :=
  bounds.mapIdx fun index bound => cutpointWord bound index

theorem cutpoint_value_word_native (width bound index : Nat) (native : ¬ bound < width) :
    cutpointValueWord width bound index = cutpointWord width index := by
  simp only [cutpointValueWord, native, if_false]

theorem cutpoint_value_word_exact (width index : Nat) :
    cutpointValueWord width width index = cutpointWord width index :=
  cutpoint_value_word_native width width index (Nat.lt_irrefl width)

theorem cutpoint_value_words_exact (widths : List Nat) :
    cutpointValueWords widths widths = cutpointWords widths := by
  apply List.ext_getElem
  · simp [cutpointValueWords, cutpointWords]
  · intro index leftBound rightBound
    simp only [cutpointValueWords, cutpointWords, List.getElem_mapIdx, List.getElem_zip,
      cutpoint_value_word_exact]

theorem cutpoint_register_words_exact (widths : List Nat) :
    cutpointRegisterWords widths = cutpointWords widths := rfl

/-- The next valuation of an edge takes the register that the edge passes. -/
def rebaseMachine {Γ : Var → Nat} (σ : Subst Γ) (words : List (WordExpr Γ)) : Subst inputWidths :=
  fun name => ((words[name.length]?).map fun word => word.denote σ).getD 0

/-- The register `target` carries the IR word `source`: the IR value is the low bits of the
register, and the register holds at most `bound` significant bits. -/
def Carries {Γ : Var → Nat} (σ : Subst Γ) (bound : Nat) (source : Word Γ) (target : WordExpr Γ) :
    Prop :=
  (target.denote σ).setWidth source.1 = denoteTerm σ source.2 ∧
  ((target.denote σ).setWidth bound).setWidth 64 = target.denote σ

def AllCarry {Γ : Var → Nat} (σ : Subst Γ) :
    List Nat → List (Word Γ) → List (WordExpr Γ) → Prop
  | [], [], [] => True
  | bound :: bounds, source :: sources, target :: targets =>
      Carries σ bound source target ∧ AllCarry σ bounds sources targets
  | _, _, _ => False

theorem all_carry_lengths {Γ : Var → Nat} {σ : Subst Γ} :
    ∀ {bounds : List Nat} {sources : List (Word Γ)} {targets : List (WordExpr Γ)},
    AllCarry σ bounds sources targets →
      bounds.length = sources.length ∧ sources.length = targets.length
  | [], [], [], _ => ⟨rfl, rfl⟩
  | _ :: _, _ :: _, _ :: _, ⟨_, rest⟩ => by
    have := all_carry_lengths rest
    simp [this.1, this.2]

theorem all_carry_get {Γ : Var → Nat} {σ : Subst Γ} :
    ∀ {bounds : List Nat} {sources : List (Word Γ)} {targets : List (WordExpr Γ)},
    AllCarry σ bounds sources targets → ∀ (index : Nat) (hb : index < bounds.length)
      (hs : index < sources.length) (ht : index < targets.length),
      Carries σ bounds[index] sources[index] targets[index]
  | [], [], [], _, _, hb, _, _ => absurd hb (by simp)
  | _ :: _, _ :: _, _ :: _, ⟨head, rest⟩, index, hb, hs, ht => by
    cases index with
    | zero => exact head
    | succ index =>
      exact all_carry_get rest index (by simpa using hb) (by simpa using hs) (by simpa using ht)

theorem cutpoint_value_word_rebase {Γ : Var → Nat} (σ : Subst Γ) (targets : List (WordExpr Γ))
    (index : Nat) (source : Word Γ) (target : WordExpr Γ) (bound : Nat)
    (found : targets[index]? = some target) (bounded : source.1 ≤ 64)
    (carries : Carries σ bound source target) :
    (cutpointValueWord source.1 bound index).denote (rebaseMachine σ targets) =
      source.denote σ := by
  have selected : rebaseMachine σ targets (inputName index) = target.denote σ := by
    simp [rebaseMachine, inputName, found]
  by_cases below : bound < source.1
  · rw [cutpointValueWord, if_pos below]
    simp only [Word.denote, denoteTerm, selected, denoteOp, BitVec.truncate_eq_setWidth]
    congr 1
    calc ((target.denote σ).setWidth bound).setWidth source.1
        = (((target.denote σ).setWidth bound).setWidth 64).setWidth source.1 := by
          rw [BitVec.setWidth_setWidth_of_le _ bounded]
      _ = denoteTerm σ source.2 := by rw [carries.2, carries.1]
  · rw [cutpoint_value_word_native _ _ _ below]
    simp only [cutpointWord, Word.denote, denoteTerm, selected, denoteOp,
      BitVec.truncate_eq_setWidth]
    rw [carries.1]

theorem cutpoint_values_rebase {Γ : Var → Nat} (σ : Subst Γ) (sources : List (Word Γ))
    (targets : List (WordExpr Γ)) (bounds : List Nat) (carry : AllCarry σ bounds sources targets)
    (bounded : ∀ word ∈ sources, word.1 ≤ 64) :
    (cutpointValueWords (sources.map Sigma.fst) bounds).map (Word.denote (rebaseMachine σ targets)) =
      sources.map (Word.denote σ) := by
  obtain ⟨lengthBounds, lengthTargets⟩ := all_carry_lengths carry
  apply List.ext_getElem
  · simp [cutpointValueWords, lengthBounds]
  · intro index leftBound rightBound
    have inside : index < sources.length := by simpa using rightBound
    have insideBounds : index < bounds.length := by omega
    have insideTargets : index < targets.length := by omega
    have each := cutpoint_value_word_rebase σ targets index sources[index] targets[index]
      bounds[index] (List.getElem?_eq_getElem insideTargets) (bounded _ (List.getElem_mem inside))
      (all_carry_get carry index insideBounds inside insideTargets)
    simpa only [List.getElem_map, cutpointValueWords, List.getElem_mapIdx, List.getElem_zip] using each

theorem cutpoint_register_value {Γ : Var → Nat} (σ : Subst Γ) (targets : List (WordExpr Γ))
    (index : Nat) (target : WordExpr Γ) (bound : Nat) (found : targets[index]? = some target)
    (high : ((target.denote σ).setWidth bound).setWidth 64 = target.denote σ) :
    (denoteTerm (rebaseMachine σ targets) (cutpointWord bound index).2).setWidth 64 =
      target.denote σ := by
  have selected : rebaseMachine σ targets (inputName index) = target.denote σ := by
    simp [rebaseMachine, inputName, found]
  simp only [cutpointWord, denoteTerm, selected, denoteOp, BitVec.truncate_eq_setWidth]
  exact high

theorem cutpoint_registers_rebase {Γ : Var → Nat} (σ : Subst Γ) (sources : List (Word Γ))
    (targets : List (WordExpr Γ)) (bounds : List Nat) (carry : AllCarry σ bounds sources targets) :
    machineInputs (rebaseMachine σ targets) (cutpointRegisterWords bounds) =
      targets.map (fun word => EvoIR.Machine.Value.int (word.denote σ)) := by
  obtain ⟨lengthBounds, lengthTargets⟩ := all_carry_lengths carry
  apply List.ext_getElem
  · simp [machineInputs, cutpointRegisterWords, lengthBounds, lengthTargets]
  · intro index leftBound rightBound
    have insideTargets : index < targets.length := by simpa using rightBound
    have insideSources : index < sources.length := by omega
    have insideBounds : index < bounds.length := by omega
    have carries := all_carry_get carry index insideBounds insideSources insideTargets
    have each := cutpoint_register_value σ targets index targets[index] bounds[index]
      (List.getElem?_eq_getElem insideTargets) carries.2
    have element : (cutpointRegisterWords bounds)[index]'(by
        simpa [cutpointRegisterWords] using insideBounds) = cutpointWord bounds[index] index := by
      simp [cutpointRegisterWords]
    simp only [machineInputs, List.getElem_map]
    rw [element]
    exact congrArg EvoIR.Machine.Value.int each

/-- The bound of a parameter of the entry. The caller passes a value below 32 bits as its register
holds it, so the register is raw (64 bits). A value of 32 or 64 bits is the zero extension. -/
def entryBound (width : Nat) : Nat := if width < 32 then 64 else width

def entryBounds (widths : List Nat) : List Nat := widths.map entryBound

/-- The valuation of an entry: input `index` is the integer register `index` of `args`. -/
def rawSubst (args : List EvoIR.Machine.Value) : Subst inputWidths := fun name =>
  match args[name.length]? with
  | some (.int raw) => raw
  | _ => 0

theorem raw_subst_input (args : List EvoIR.Machine.Value) (index : Nat) (raw : BitVec 64)
    (found : args[index]? = some (.int raw)) : rawSubst args (inputName index) = raw := by
  simp [rawSubst, inputName, found]

/-- The IR values of the entry cutpoint are the source values for the machine arguments `args`. -/
theorem entry_value_words (values : List Source.Value) (args : List EvoIR.Machine.Value)
    (related : EvoIR.Machine.ArgsRelated values args) (widths : List Nat)
    (same : values.map (fun value => value.type.width) = widths) :
    (cutpointValueWords widths (entryBounds widths)).map (Word.denote (rawSubst args)) =
      values.map sourceValueIR := by
  subst same
  apply List.ext_getElem
  · simp [cutpointValueWords, entryBounds]
  · intro i left right
    have hv : i < values.length := by simpa using right
    have ha : i < args.length := by have := related.1; omega
    obtain ⟨raw, found, low, _⟩ := related.2 i hv ha
    have selected : rawSubst args (inputName i) = raw :=
      raw_subst_input args i raw (by simp [ha, found])
    have native : ¬ entryBound values[i].type.width < values[i].type.width := by
      unfold entryBound; split <;> omega
    simp only [List.getElem_map, cutpointValueWords, entryBounds, List.getElem_mapIdx,
      List.getElem_zip, cutpoint_value_word_native _ _ _ native]
    simp only [cutpointWord, Word.denote, denoteTerm, selected, denoteOp,
      BitVec.truncate_eq_setWidth, sourceValueIR, low]

/-- The registers of the entry cutpoint are the machine arguments `args`. -/
theorem entry_register_words (values : List Source.Value) (args : List EvoIR.Machine.Value)
    (related : EvoIR.Machine.ArgsRelated values args) (widths : List Nat)
    (same : values.map (fun value => value.type.width) = widths) :
    machineInputs (rawSubst args) (cutpointRegisterWords (entryBounds widths)) = args := by
  subst same
  apply List.ext_getElem
  · simp [machineInputs, cutpointRegisterWords, entryBounds, related.1]
  · intro i left right
    have hv : i < values.length := by have := related.1; omega
    obtain ⟨raw, found, low, high⟩ := related.2 i hv right
    have selected : rawSubst args (inputName i) = raw :=
      raw_subst_input args i raw (by simp [right, found])
    have insideBounds : i < (entryBounds (values.map fun value => value.type.width)).length := by
      simpa [entryBounds] using hv
    have element : (cutpointRegisterWords (entryBounds (values.map fun value => value.type.width)))[i]'(by
        simpa [cutpointRegisterWords] using insideBounds) =
        cutpointWord (entryBound values[i].type.width) i := by
      simp [cutpointRegisterWords, entryBounds]
    simp only [machineInputs, List.getElem_map]
    rw [element]
    simp only [cutpointWord, denoteTerm, selected, denoteOp, BitVec.truncate_eq_setWidth, found]
    congr 1
    by_cases narrow : values[i].type.width < 32
    · simp [entryBound, narrow]
    · have wide := high (by omega)
      unfold entryBound
      rw [if_neg narrow, low]
      exact wide.symm

theorem scalar_source_binding (block : IR.Block) (words : List (Word inputWidths))
    (scope : Scope inputWidths)
    (bound : bindSlots (fun _ => .world) block.parameters (words.map Slot.word) = some scope)
    (σ : Subst inputWidths) :
    IR.bind block.parameters (words.map (Word.denote σ)) =
      .ok (scope.denote σ (fun _ => .world)) := by
  have exactBind := bind_slots_sound σ (fun _ => .world) (fun _ => .world) (by intro id; rfl)
    block.parameters (words.map Slot.word) scope bound
  simpa only [List.map_map, Function.comp_def, Slot.denote] using exactBind

theorem scalar_target_binding (block : EvoIR.Machine.Block) (words : List (Word inputWidths))
    (bank : Bank inputWidths)
    (bound : ∀ σ, EvoIR.Machine.bind [] block.args
      ((words.map WordExpr.input).map fun word => EvoIR.Machine.Value.int (word.denote σ)) =
        .ok (bankDenote σ bank))
    (σ : Subst inputWidths) :
    EvoIR.Machine.bind [] block.args (machineInputs σ words) = .ok (bankDenote σ bank) := by
  simpa only [machineInputs, List.map_map, Function.comp_def, WordExpr.denote] using bound σ

structure ScalarCutpoint (sf : IR.Function) (tf : EvoIR.Machine.Function) where
  sourceBlock : IR.Block
  targetBlock : EvoIR.Machine.Block
  widths : List Nat
  bounds : List Nat
  bounded : ∀ width ∈ widths, width ≤ 64
  scope : Scope inputWidths
  bank : Bank inputWidths
  sourceFound : sf.blocks.find? (·.name == sourceBlock.name) = some sourceBlock
  targetFound : tf.blocks.find? (·.id == targetBlock.id) = some targetBlock
  sourceBinding : ∀ σ,
    IR.bind sourceBlock.parameters ((cutpointValueWords widths bounds).map (Word.denote σ)) =
      .ok (scope.denote σ (fun _ => .world))
  targetBinding : ∀ σ,
    EvoIR.Machine.bind [] targetBlock.args (machineInputs σ (cutpointRegisterWords bounds)) =
      .ok (bankDenote σ bank)

private def scalarWidths : List IR.Binding → Option (List Nat)
  | [] => some []
  | binding :: rest => do
    let .bits width := binding.type | none
    let tail ← scalarWidths rest
    return width :: tail

/-- A parameter of the entry takes `entryBounds`. Without `known` every other parameter is the zero
extension of its IR value. With it, a parameter takes the bound that the width facts of the MIR
give to its register. -/
def parameterBounds (known : Option EvoIR.Machine.WidthFacts.Known) (entry : Bool)
    (widths : List Nat) (args : List EvoIR.Machine.VReg) : List Nat :=
  if entry then entryBounds widths else
  match known with
  | none => widths
  | some known => (widths.zip args).map fun (width, reg) =>
      EvoIR.Machine.WidthFacts.parameterBound known width reg

def scalarCutpoint (sf : IR.Function) (tf : EvoIR.Machine.Function)
    (sourceLabel : String) (targetId : Nat)
    (known : Option EvoIR.Machine.WidthFacts.Known := none) : Option (ScalarCutpoint sf tf) := do
  let sb : {b // sf.blocks.find? (·.name == sourceLabel) = some b} ←
    match found : sf.blocks.find? (·.name == sourceLabel) with
    | none => none
    | some b => some ⟨b, found⟩
  let tb : {b // tf.blocks.find? (·.id == targetId) = some b} ←
    match found : tf.blocks.find? (·.id == targetId) with
    | none => none
    | some b => some ⟨b, found⟩
  let widths ← scalarWidths sb.val.parameters
  if bounded : ∀ width ∈ widths, width ≤ 64 then
    let bounds := parameterBounds known (decide (sf.blocks.head? = some sb.val) && tb.val.id == 0)
      widths tb.val.args
    let words := cutpointValueWords widths bounds
    let scope : {scope // bindSlots (fun _ => .world) sb.val.parameters
        (words.map Slot.word) = some scope} ←
      match found : bindSlots (fun _ => .world) sb.val.parameters (words.map Slot.word) with
      | none => none
      | some scope => some ⟨scope, found⟩
    let bank ← bindWords tb.val.args ((cutpointRegisterWords bounds).map WordExpr.input)
    have sourceName : sb.val.name = sourceLabel := by simpa using List.find?_some sb.property
    have targetName : tb.val.id = targetId := by simpa using List.find?_some tb.property
    return {
      sourceBlock := sb.val, targetBlock := tb.val, widths, bounds, bounded,
      scope := scope.val, bank := bank.val
      sourceFound := by simpa only [sourceName] using sb.property
      targetFound := by simpa only [targetName] using tb.property
      sourceBinding := scalar_source_binding sb.val words scope.val scope.property
      targetBinding := scalar_target_binding tb.val (cutpointRegisterWords bounds) bank.val bank.property }
  else none

def readSourceWords {Γ : Var → Nat} (scope : Scope Γ) : (ids : List Nat) →
    Option {words : List (Word Γ) // ∀ σ,
      ids.mapM (IR.lookup (scope.denote σ (fun _ => .world))) =
        .ok (words.map (Word.denote σ))}
  | [] => some ⟨[], by intro σ; rfl⟩
  | id :: rest => do
    let word : {word // scope.word id = some word} ←
      match found : scope.word id with
      | none => none
      | some word => some ⟨word, found⟩
    let tail ← readSourceWords scope rest
    return ⟨word.val :: tail.val, by
      intro σ
      have read := word_lookup_sound σ (fun _ => .world) scope id word.val word.property
      simp only [List.mapM_cons, read, tail.property σ, List.map_cons,
        bind, Except.bind, pure, Except.pure]⟩

theorem exact_word_carries {Γ : Var → Nat} (σ : Subst Γ) (bound : Nat) (source : Word Γ)
    (target : WordExpr Γ) (fits : source.1 ≤ bound ∧ bound ≤ 64)
    (value : target.denote σ = (denoteTerm σ source.2).setWidth 64) : Carries σ bound source target := by
  have width : source.1 ≤ 64 := by omega
  refine ⟨?_, ?_⟩
  · rw [value, BitVec.setWidth_setWidth_of_le _ width, BitVec.setWidth_eq]
  · rw [value, BitVec.setWidth_setWidth_of_le _ fits.2, BitVec.setWidth_setWidth (by omega)]

/-- The zero extensions of the words, as registers, carry the words under the bounds of an entry. -/
theorem all_carry_entry_inputs {Γ : Var → Nat} (σ : Subst Γ) :
    ∀ (words : List (Word Γ)), (∀ word ∈ words, word.1 ≤ 64) →
      AllCarry σ (entryBounds (words.map Sigma.fst)) words (words.map WordExpr.input)
  | [], _ => trivial
  | word :: rest, bounded => by
    have fits : word.1 ≤ entryBound word.1 ∧ entryBound word.1 ≤ 64 := by
      have := bounded word (List.mem_cons_self ..)
      unfold entryBound
      split <;> omega
    exact ⟨exact_word_carries σ (entryBound word.1) word (.input word) fits rfl,
      all_carry_entry_inputs σ rest (fun other member => bounded other (List.mem_cons_of_mem _ member))⟩

theorem checked_word_carries {Γ : Var → Nat} (σ : Subst Γ) (bound : Nat) (source : Word Γ)
    (target : WordExpr Γ) (quoted : Term Γ 64) (value : denoteTerm σ quoted = target.denote σ)
    (low : denoteTerm σ (view source.1 quoted) = denoteTerm σ source.2)
    (high : denoteTerm σ (encode (view bound quoted)) = denoteTerm σ quoted) :
    Carries σ bound source target := by
  refine ⟨?_, ?_⟩
  · rwa [view_sound, value] at low
  · rwa [encode_sound, view_sound, value] at high

/-- A register that is the zero extension of the IR word carries it for every bound at least
the width. Any other register is tested for its low bits and for its bound. -/
def carriesUnder {Γ : Var → Nat} (checks : List (Guard Γ)) (bound : Nat) (source : Word Γ)
    (target : WordExpr Γ) :
    Option (PLift (∀ σ, guards σ checks = .ok () → Carries σ bound source target)) :=
  let exact : Option (PLift (∀ σ, guards σ checks = .ok () → Carries σ bound source target)) :=
    if fits : source.1 ≤ bound ∧ bound ≤ 64 then
      match checkWordUnder checks source target with
      | some equal => some ⟨fun σ passed => exact_word_carries σ bound source target fits (equal.down σ passed)⟩
      | none => none
    else none
  match exact with
  | some carried => some carried
  | none => do
    let quoted ← wordDiagram target
    let low ← checkTermUnder checks (view source.1 quoted.val) source.2
    let high ← checkTermUnder checks (encode (view bound quoted.val)) quoted.val
    return ⟨fun σ passed => checked_word_carries σ bound source target quoted.val (quoted.property σ)
      (low.down σ passed) (high.down σ passed)⟩

def matchCarries {Γ : Var → Nat} (checks : List (Guard Γ)) :
    (bounds : List Nat) → (sources : List (Word Γ)) → (targets : List (WordExpr Γ)) →
    Option (PLift (∀ σ, guards σ checks = .ok () → AllCarry σ bounds sources targets))
  | [], [], [] => some ⟨by intro σ passed; trivial⟩
  | bound :: bounds, source :: sources, target :: targets => do
    let head ← carriesUnder checks bound source target
    let tail ← matchCarries checks bounds sources targets
    return ⟨by intro σ passed; exact ⟨head.down σ passed, tail.down σ passed⟩⟩
  | _, _, _ => none

theorem scalar_edge_sound {Γ : Var → Nat} {sf : IR.Function} {tf : EvoIR.Machine.Function}
    (point : ScalarCutpoint sf tf) (scope : Scope Γ) (bank : Bank Γ)
    (sourceEdge : IR.Edge) (targetId : Nat) (targetArgs : List EvoIR.Machine.VReg)
    (checks : List (Guard Γ))
    (sourceName : sourceEdge.block = point.sourceBlock.name) (targetName : targetId = point.targetBlock.id)
    (sourceWords : List (Word Γ))
    (sourceRead : ∀ σ, sourceEdge.arguments.mapM (IR.lookup (scope.denote σ (fun _ => .world))) =
      .ok (sourceWords.map (Word.denote σ)))
    (targetWords : List (WordExpr Γ))
    (targetRead : ∀ σ, targetArgs.mapM (EvoIR.Machine.read (bankDenote σ bank)) =
      .ok (targetWords.map fun word => EvoIR.Machine.Value.int (word.denote σ)))
    (carried : ∀ σ, guards σ checks = .ok () → AllCarry σ point.bounds sourceWords targetWords)
    (sameWidths : sourceWords.map Sigma.fst = point.widths) :
    ∀ σ owner incoming sourceBlock targetBlock sourcePC targetPC,
      guards σ checks = .ok () →
      ∃ next : Subst inputWidths,
        IR.jump sf ⟨sf.name, sourceBlock, sourcePC, scope.denote σ (fun _ => .world), owner⟩ sourceEdge =
          .ok ⟨sf.name, point.sourceBlock.name, 0, point.scope.denote next (fun _ => .world), owner⟩ ∧
        EvoIR.Machine.jump .ssa tf
          ⟨tf.name, targetBlock, targetPC, bankDenote σ bank, owner, incoming⟩ targetId targetArgs =
          .ok ⟨tf.name, point.targetBlock.id, 0, bankDenote next point.bank, owner, incoming⟩ := by
  intro σ owner incoming sourceBlock targetBlock sourcePC targetPC passed
  let next := rebaseMachine σ targetWords
  have carry := carried σ passed
  have bounded : ∀ word ∈ sourceWords, word.1 ≤ 64 := by
    intro word member
    apply point.bounded word.1
    rw [← sameWidths]
    exact List.mem_map.mpr ⟨word, member, rfl⟩
  have sourceBind := point.sourceBinding next
  rw [← sameWidths, cutpoint_values_rebase σ sourceWords targetWords point.bounds carry bounded]
    at sourceBind
  have targetBind := point.targetBinding next
  rw [cutpoint_registers_rebase σ sourceWords targetWords point.bounds carry] at targetBind
  refine ⟨next, ?_, ?_⟩
  · simp only [IR.jump, sourceName, point.sourceFound, sourceRead σ, bind, Except.bind, sourceBind,
      pure, Except.pure]
  · simp only [EvoIR.Machine.jump, targetName, point.targetFound, targetRead σ, bind, Except.bind,
      targetBind, pure, Except.pure]

/-- Both real edge evaluators bind one captured vector. The successor gets a
fresh valuation, so a backedge cannot inherit an earlier iteration's terms. -/
def scalarEdge {Γ : Var → Nat} {sf : IR.Function} {tf : EvoIR.Machine.Function}
    (point : ScalarCutpoint sf tf) (scope : Scope Γ) (bank : Bank Γ)
    (sourceEdge : IR.Edge) (targetId : Nat) (targetArgs : List EvoIR.Machine.VReg)
    (checks : List (Guard Γ) := []) :
    Option (PLift (∀ σ owner incoming sourceBlock targetBlock sourcePC targetPC,
      guards σ checks = .ok () →
      ∃ next : Subst inputWidths,
        IR.jump sf ⟨sf.name, sourceBlock, sourcePC, scope.denote σ (fun _ => .world), owner⟩ sourceEdge =
          .ok ⟨sf.name, point.sourceBlock.name, 0, point.scope.denote next (fun _ => .world), owner⟩ ∧
        EvoIR.Machine.jump .ssa tf
          ⟨tf.name, targetBlock, targetPC, bankDenote σ bank, owner, incoming⟩ targetId targetArgs =
          .ok ⟨tf.name, point.targetBlock.id, 0, bankDenote next point.bank, owner, incoming⟩)) := do
  if sourceName : sourceEdge.block = point.sourceBlock.name then
    if targetName : targetId = point.targetBlock.id then
      let sourceWords ← readSourceWords scope sourceEdge.arguments
      let targetWords ← readWords bank targetArgs
      let carried ← matchCarries checks point.bounds sourceWords.val targetWords.val
      if sameWidths : sourceWords.val.map Sigma.fst = point.widths then
        return ⟨scalar_edge_sound point scope bank sourceEdge targetId targetArgs checks sourceName
          targetName sourceWords.val sourceWords.property targetWords.val targetWords.property
          carried.down sameWidths⟩
      else none
    else none
  else none

end EvoIR.Core.Symbolic.MachineSelection
