import EvoIR.Core.CallFlow
import EvoIR.Core.SwitchSource

/-! The `switch` statement when a callee may fault inside it. The diagram of a body keeps the
actual activation of a failing callee, as `ContextFlowDiagram` does. -/
namespace EvoIR.Core.Symbolic

theorem context_switch_select_frame {Γ : Var → Nat} (p : Source.Program) (locals : LocalStore Γ)
    (word : CWord Γ) (labels : List Source.SwitchLabel) (items : List Source.BlockItem)
    (arm : Nat → FlowTree Γ)
    (armOk : ∀ q ∈ labels.map (·.position) ++ [items.length],
      ContextFlowDiagram p locals (.statement (.compound (items.drop q))) (arm q)) :
    ContextFrameDiagram p locals (.switchSelect labels items) word
      (selectTree FlowTree.branch (fun q => (arm q).leaveSwitch) (caseTests word labels)
        (defaultPosition labels items.length)) := by
  intro σ fid k
  have chosen := select_tree_eval σ FlowTree.branch (fun q => (arm q).leaveSwitch)
    (FlowTree.denote σ) (fun _ _ _ => rfl) (caseTests word labels)
    (defaultPosition labels items.length)
  rw [chosen, chain_start_value, FlowTree.leave_switch_denote]
  have run := armOk (Source.switchStart labels ((word.denote σ).cast (word.denote σ).type.promote)
      items.length) (Source.switch_start_mem labels _ _) σ fid (.switchEnd :: k)
  have dispatch := Source.switch_dispatch_step p (locals.denote σ) k fid labels items (word.denote σ)
  cases result : ((arm (Source.switchStart labels
      ((word.denote σ).cast (word.denote σ).type.promote) items.length)).denote σ).2 with
  | error fault =>
    simp only [result, Except.map] at run ⊢
    obtain ⟨failedLocals, failedK, failedFid, steps⟩ := run
    exact ⟨failedLocals, failedK, failedFid, .next dispatch steps⟩
  | ok flow =>
    simp only [result, Except.map] at run ⊢
    exact .next dispatch (run.trans (.next (Source.switch_end_step p _ k fid flow) (.refl _)))

def switchContextDiagram {Γ : Var → Nat} (p : Source.Program) (locals : LocalStore Γ)
    (labels : List Source.SwitchLabel) (items : List Source.BlockItem) (word : CWord Γ)
    (arm : (q : Nat) → Option {tree : FlowTree Γ //
      ContextFlowDiagram p locals (.statement (.compound (items.drop q))) tree}) :
    Option {tree : FlowTree Γ // ContextFrameDiagram p locals (.switchSelect labels items) word tree} :=
  if all : ∀ q ∈ labels.map (·.position) ++ [items.length], (arm q).isSome = true then
    let trees : Nat → FlowTree Γ := fun q =>
      match arm q with
      | some t => t.val
      | none => .value locals .normal
    some ⟨selectTree FlowTree.branch (fun q => (trees q).leaveSwitch) (caseTests word labels)
        (defaultPosition labels items.length),
      context_switch_select_frame p locals word labels items trees (by
        intro q member
        have present := all q member
        cases found : arm q with
        | none => simp [found] at present
        | some t => simpa [trees, found] using t.property)⟩
  else none

end EvoIR.Core.Symbolic
