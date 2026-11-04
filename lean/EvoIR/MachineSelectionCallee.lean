import EvoIR.MachineSelectionTokenFunction
import EvoIR.MachineSelectionCallEntry
import EvoIR.MachineProgress

/-! Instantiating a previously checked function at the actual call entry.
Canonical cutpoint inputs are rebased from the entire logical argument vector and from the
registers of the call: the registers carry the arguments under the bounds of the callee entry
(`CheckedTokenFunction.rawEntry`). A register of a parameter below 32 bits may hold any bits above
the width, because the checked function reads it as it reads the entry registers. The incoming
private memory and both suspended caller stacks are arbitrary; neither termination nor a caller
continuation theorem is required. -/
namespace EvoIR.Core.Symbolic.MachineSelection

structure TokenCallee (source : IR.Program) (target : EvoIR.Machine.Program) where
  name : String
  type : Source.IntType
  checked : CheckedTokenFunction source target name type

/-- The checked function entered with the words `args` and the `registers` that carry them under
the bounds of its entry. -/
def TokenCalleeRegistersDiagram (function : CheckedTokenFunction source target name type)
    (args : List (Word inputWidths)) (registers : List (WordExpr inputWidths)) : Prop :=
  ∀ σ memory owner nextFrame sourceStack targetStack observationType
      (sourceActivation : IR.Activation) (targetActivation : EvoIR.Machine.Activation),
    AllCarry σ function.first.bounds args registers →
    IR.enter function.sourceFunction (tokenInputValues σ args memory) owner = .ok sourceActivation →
    EvoIR.Machine.enter function.targetFunction (registerValues σ registers) owner =
      .ok targetActivation →
    Transition.OpenCheckpoint (IR.step source) (EvoIR.Machine.step .ssa target)
      (observeTarget observationType) (EvoIR.Machine.observe observationType)
      (TokenReturnBoundary type owner sourceStack targetStack)
      ⟨.running sourceActivation, sourceStack, nextFrame⟩
      ⟨.running targetActivation, targetStack, nextFrame, memory⟩

theorem token_callee_registers (function : CheckedTokenFunction source target name type)
    (args : List (Word inputWidths)) (registers : List (WordExpr inputWidths))
    (widths : function.first.widths = args.map Sigma.fst) :
    TokenCalleeRegistersDiagram function args registers := by
  intro σ memory owner nextFrame sourceStack targetStack observationType sourceActivation
    targetActivation carry sourceEntered targetEntered
  let next := rebaseMachine σ registers
  have bounded : ∀ word ∈ args, word.1 ≤ 64 := by
    intro word member
    apply function.first.bounded word.1
    rw [widths]
    exact List.mem_map.mpr ⟨word, member, rfl⟩
  have canonicalSource := function.sourceEntry next memory owner
  have sourceInputs : (cutpointValueWords function.first.widths function.first.bounds).map
      (Word.denote next) = args.map (Word.denote σ) := by
    rw [widths]
    exact cutpoint_values_rebase σ args registers function.first.bounds carry bounded
  simp only [tokenInputValues, sourceInputs] at canonicalSource
  have actualSource := Except.ok.inj (sourceEntered.symm.trans canonicalSource)
  have canonicalTarget := function.targetEntry next owner
  rw [cutpoint_registers_rebase σ args registers function.first.bounds carry] at canonicalTarget
  have actualTarget := Except.ok.inj (targetEntered.symm.trans canonicalTarget)
  rw [actualSource, actualTarget]
  exact function.body.openBody owner sourceStack targetStack observationType _ _
    ⟨function.first, function.member, next, nextFrame, registerValues σ registers, memory, rfl, rfl⟩

def tokenCalleeRegisters (function : CheckedTokenFunction source target name type)
    (args : List (Word inputWidths)) (registers : List (WordExpr inputWidths)) :
    Option (PLift (TokenCalleeRegistersDiagram function args registers)) :=
  if widths : function.first.widths = args.map Sigma.fst then
    some ⟨token_callee_registers function args registers widths⟩
  else none

def TokenCalleeArgumentsDiagram (function : CheckedTokenFunction source target name type)
    (args : List (Word inputWidths)) : Prop :=
  ∀ σ memory owner nextFrame sourceStack targetStack observationType
      (sourceActivation : IR.Activation) (targetActivation : EvoIR.Machine.Activation),
    IR.enter function.sourceFunction (tokenInputValues σ args memory) owner = .ok sourceActivation →
    EvoIR.Machine.enter function.targetFunction (machineInputs σ args) owner = .ok targetActivation →
    Transition.OpenCheckpoint (IR.step source) (EvoIR.Machine.step .ssa target)
      (observeTarget observationType) (EvoIR.Machine.observe observationType)
      (TokenReturnBoundary type owner sourceStack targetStack)
      ⟨.running sourceActivation, sourceStack, nextFrame⟩
      ⟨.running targetActivation, targetStack, nextFrame, memory⟩

/-- The zero extensions of the arguments are registers that carry them. -/
theorem token_callee_arguments (function : CheckedTokenFunction source target name type)
    (args : List (Word inputWidths)) (widths : function.first.widths = args.map Sigma.fst) :
    TokenCalleeArgumentsDiagram function args := by
  intro σ memory owner nextFrame sourceStack targetStack observationType sourceActivation
    targetActivation sourceEntered targetEntered
  have bounded : ∀ word ∈ args, word.1 ≤ 64 := by
    intro word member
    apply function.first.bounded word.1
    rw [widths]
    exact List.mem_map.mpr ⟨word, member, rfl⟩
  have carry : AllCarry σ function.first.bounds args (args.map WordExpr.input) := by
    rw [function.rawEntry, widths]
    exact all_carry_entry_inputs σ args bounded
  rw [← register_values_input] at targetEntered
  exact token_callee_registers function args (args.map WordExpr.input) widths σ memory owner
    nextFrame sourceStack targetStack observationType sourceActivation targetActivation carry
    sourceEntered targetEntered

def tokenCalleeArguments (function : CheckedTokenFunction source target name type)
    (args : List (Word inputWidths)) : Option (PLift (TokenCalleeArgumentsDiagram function args)) :=
  if widths : function.first.widths = args.map Sigma.fst then
    some ⟨token_callee_arguments function args widths⟩
  else none

/-- Both auxiliary argument vectors receive actual standalone machine
progress from the all-argument callee certificate, at arbitrary memory and
frame state. This never assumes progress for the suspended caller. -/
theorem token_callee_progress (function : CheckedTokenFunction source target name type)
    (args : List (Word inputWidths)) (body : TokenCalleeArgumentsDiagram function args)
    (σ : Subst inputWidths) (memory : IR.Memory) (owner nextFrame : Nat)
    (sourceActivation : IR.Activation) (targetActivation : EvoIR.Machine.Activation)
    (sourceEntered : IR.enter function.sourceFunction (tokenInputValues σ args memory) owner = .ok sourceActivation)
    (targetEntered : EvoIR.Machine.enter function.targetFunction (machineInputs σ args) owner = .ok targetActivation) :
    EvoIR.Machine.ObservedProgress .ssa target type ⟨.running targetActivation, [], nextFrame, memory⟩ := by
  exact ((body σ memory owner nextFrame [] [] type sourceActivation targetActivation sourceEntered targetEntered).finish
    (token_return_boundary_refines source target type owner)).progress

end EvoIR.Core.Symbolic.MachineSelection
