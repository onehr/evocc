import EvoIR.MachineSelectionEntry
import EvoIR.MachineSelectionConditional
import EvoIR.Core.PrivateBindings

/-!
Erase only the actual memory/world SSA tokens, not scalar call arguments.
The environment carries an arbitrary concrete private-memory snapshot. Pure
spans already quantify this environment, so scalar quoting needs no second
integer interpreter or empty-memory substitution.
-/
namespace EvoIR.Core.Symbolic.MachineSelection

def tokenEnvironment (memory : IR.Memory) : Nat → IR.Value :=
  privateToken [.memory memory, .world]

def tokenTypes : Nat → IR.Ty := privateTokenType [.memory, .world]

theorem token_environment_typed (memory : IR.Memory) (id : Nat) :
    (tokenEnvironment memory id).type = tokenTypes id :=
  private_token_typed [.memory memory, .world] [.memory, .world] rfl id

def tokenInputSlots (args : List (Word Γ)) : List (Slot Γ) :=
  args.map Slot.word ++ [.opaque 0, .opaque 1]

def tokenInputValues (σ : Subst Γ) (args : List (Word Γ)) (memory : IR.Memory) : List IR.Value :=
  args.map (Word.denote σ) ++ [.memory memory, .world]

def tokenInputTypes (args : List (Word Γ)) : List IR.Ty :=
  args.map (fun word => .bits word.1) ++ [.memory, .world]

theorem token_input_denote (σ : Subst Γ) (args : List (Word Γ)) (memory : IR.Memory) :
    (tokenInputSlots args).map (Slot.denote σ (tokenEnvironment memory)) =
      tokenInputValues σ args memory := by
  simp [tokenInputSlots, tokenInputValues, Slot.denote, tokenEnvironment, privateToken,
    List.map_map, Function.comp_def]

theorem token_input_types (σ : Subst Γ) (args : List (Word Γ)) (memory : IR.Memory) :
    (tokenInputValues σ args memory).map IR.Value.type = tokenInputTypes args := by
  simp [tokenInputValues, tokenInputTypes, List.map_map, Function.comp_def, Word.denote,
    IR.Value.type]

/-- Bind the complete actual source signature, including its two erased
effect tokens. The paired MIR entry still receives every scalar argument. -/
def sourceTokenEntry {Γ : Var → Nat} (function : IR.Function) (args : List (Word Γ)) :
    Option {entry : IR.Block × Scope Γ // ∀ σ memory owner,
      IR.enter function (tokenInputValues σ args memory) owner =
        .ok ⟨function.name, entry.1.name, 0,
          entry.2.denote σ (tokenEnvironment memory), owner⟩} := do
  let block : {block // function.blocks.head? = some block} ←
    match found : function.blocks.head? with
    | none => none
    | some block => some ⟨block, found⟩
  if signature : function.parameters = tokenInputTypes args then
    if blockTypes : block.val.parameters.map IR.Binding.type = function.parameters then
      let scope : {scope // bindSlots tokenTypes block.val.parameters (tokenInputSlots args) = some scope} ←
        match bound : bindSlots tokenTypes block.val.parameters (tokenInputSlots args) with
        | none => none
        | some scope => some ⟨scope, bound⟩
      return ⟨(block.val, scope.val), by
        intro σ memory owner
        have bound := bind_slots_sound σ (tokenEnvironment memory) tokenTypes
          (token_environment_typed memory) block.val.parameters (tokenInputSlots args)
          scope.val scope.property
        rw [token_input_denote] at bound
        have types : (tokenInputValues σ args memory).map IR.Value.type = function.parameters :=
          (token_input_types σ args memory).trans signature.symm
        simp [IR.enter, types, block.property, blockTypes, bound,
          Bind.bind, Except.bind, Pure.pure, Except.pure]⟩
    else none
  else none

theorem token_edge_sound {Γ : Var → Nat} (σ : Subst Γ) (memory : IR.Memory)
    (function : IR.Function) (activation : IR.Activation) (scope next : Scope Γ)
    (successor : IR.Edge) (values : activation.values = scope.denote σ (tokenEnvironment memory))
    (accepted : edge tokenTypes function scope successor = some next) :
    IR.jump function activation successor = .ok {activation with block := successor.block, pc := 0, values := next.denote σ (tokenEnvironment memory)} :=
  edge_sound σ (tokenEnvironment memory) tokenTypes (token_environment_typed memory)
    function activation scope next successor values accepted

end EvoIR.Core.Symbolic.MachineSelection
