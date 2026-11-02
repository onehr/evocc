import EvoIR.Core.FlowTree

/-! The dispatch of a `switch` (C11 6.8.4.2). The machine runs the statements of the body from
the first `case` label whose constant, converted to the promoted type of the selector, equals
the selector; else from the `default` label; else it runs none. A `break` leaves the `switch`.
The symbolic form is a chain of equality tests on the selector word, in label order, and its
leaves are the statements from the chosen label on. -/
namespace EvoIR.Core.Source

theorem promoted_cast (v : Value) : v.cast v.type.promoted = v := value_cast_self v

theorem switch_start_mem (labels : List SwitchLabel) (v : Value) (length : Nat) :
    switchStart labels v length ∈ labels.map (·.position) ++ [length] := by
  unfold switchStart
  split
  · rename_i l found
    exact List.mem_append_left _ (List.mem_map_of_mem (List.mem_of_find?_eq_some found))
  · split
    · rename_i l found
      exact List.mem_append_left _ (List.mem_map_of_mem (List.mem_of_find?_eq_some found))
    · exact List.mem_append_right _ (List.mem_singleton_self _)

theorem switch_dispatch_step (p : Program) (locals : Locals) (k : List Frame) (fid : Nat)
    (labels : List SwitchLabel) (items : List BlockItem) (v : Value) :
    Step p ⟨.value v, locals, .switchSelect labels items :: k, fid⟩
      ⟨.statement (.compound (items.drop (switchStart labels v items.length))), locals,
        .switchEnd :: k, fid⟩ := by
  simp only [Step, step, resumeValue, promoted_cast]

theorem switch_end_step (p : Program) (locals : Locals) (k : List Frame) (fid : Nat)
    (flow : Flow) :
    Step p ⟨.flow flow, locals, .switchEnd :: k, fid⟩ ⟨.flow flow.leaveSwitch, locals, k, fid⟩ := by
  cases flow <;> rfl

end EvoIR.Core.Source

namespace EvoIR.Core.Symbolic

def SymbolicFlow.leaveSwitch {Γ : Var → Nat} : SymbolicFlow Γ → SymbolicFlow Γ
  | .break => .normal
  | flow => flow

theorem SymbolicFlow.leave_switch_denote {Γ : Var → Nat} (σ : Subst Γ) (flow : SymbolicFlow Γ) :
    flow.leaveSwitch.denote σ = (flow.denote σ).leaveSwitch := by
  cases flow <;> rfl

/-- The statement exits of the body of a `switch`: `break` ends the `switch` normally. -/
def FlowTree.leaveSwitch {Γ : Var → Nat} : FlowTree Γ → FlowTree Γ
  | .value locals flow => .value locals flow.leaveSwitch
  | .checked locals guard next => .checked locals guard next.leaveSwitch
  | .branch condition yes no => .branch condition yes.leaveSwitch no.leaveSwitch

theorem FlowTree.leave_switch_denote {Γ : Var → Nat} (σ : Subst Γ) (tree : FlowTree Γ) :
    tree.leaveSwitch.denote σ =
      ((tree.denote σ).1, (tree.denote σ).2.map Source.Flow.leaveSwitch) := by
  induction tree with
  | value locals flow =>
    simp only [leaveSwitch, denote, SymbolicFlow.leave_switch_denote]
    rfl
  | checked locals guard next ih =>
    simp only [leaveSwitch, denote]
    cases guards σ [guard] with
    | error fault => rfl
    | ok _ => exact ih
  | branch condition yes no first second =>
    simp only [leaveSwitch, denote]
    split <;> assumption

/-- The test that a `case` constant selects the word. The constant converts to the type of the
word at once, as `Label.matches` converts it. -/
def caseCondition {Γ : Var → Nat} (type : Source.IntType) (term : Term Γ type.width)
    (labelType : Source.IntType) (bits : Nat) : Term Γ 1 :=
  .cmp .eq term (.const type.width ((Source.Value.ofNat labelType bits).cast type).bits)

/-- The tests of the `case` labels in order, each with the position that it selects. -/
def caseTests {Γ : Var → Nat} (word : CWord Γ) : List Source.SwitchLabel → List (Term Γ 1 × Nat)
  | [] => []
  | ⟨.case t bits, position⟩ :: rest =>
    (caseCondition word.type word.term t bits, position) :: caseTests word rest
  | ⟨.default, _⟩ :: rest => caseTests word rest

/-- The position of the first `default` label, else the end of the body. -/
def defaultPosition (labels : List Source.SwitchLabel) (length : Nat) : Nat :=
  match labels.find? (·.label == .default) with
  | some l => l.position
  | none => length

def chainStart {Γ : Var → Nat} (σ : Subst Γ) (tests : List (Term Γ 1 × Nat)) (fallback : Nat) : Nat :=
  match tests.find? (fun test => (denoteTerm σ test.1).toNat != 0) with
  | some test => test.2
  | none => fallback

theorem chain_start_cons {Γ : Var → Nat} (σ : Subst Γ) (condition : Term Γ 1) (position fallback : Nat)
    (rest : List (Term Γ 1 × Nat)) :
    chainStart σ ((condition, position) :: rest) fallback =
      if (denoteTerm σ condition).toNat != 0 then position else chainStart σ rest fallback := by
  by_cases h : (denoteTerm σ condition).toNat = 0 <;> simp [chainStart, List.find?_cons, h]

theorem case_condition_sound {Γ : Var → Nat} (σ : Subst Γ) (word : CWord Γ)
    (t : Source.IntType) (bits : Nat) :
    ((denoteTerm σ (caseCondition word.type word.term t bits)).toNat != 0) =
      (Source.Label.case t bits).matches (word.denote σ) := by
  have key (b : Bool) : (b.toNat != 0) = b := by cases b <;> rfl
  simp [caseCondition, denoteTerm, denoteOp, Source.Label.matches, CWord.denote, key]
  rfl

theorem chain_start_cases {Γ : Var → Nat} (σ : Subst Γ) (word : CWord Γ)
    (labels : List Source.SwitchLabel) (fallback : Nat) :
    chainStart σ (caseTests word labels) fallback =
      match labels.find? (·.label.matches (word.denote σ)) with
      | some l => l.position
      | none => fallback := by
  induction labels with
  | nil => simp [caseTests, chainStart]
  | cons l rest ih =>
    obtain ⟨label, position⟩ := l
    cases label with
    | «case» t bits =>
      simp only [caseTests, chain_start_cons, case_condition_sound, List.find?_cons]
      cases (Source.Label.case t bits).matches (word.denote σ) <;> simp [ih]
    | «default» =>
      simp [caseTests, Source.Label.matches, ih]

theorem chain_start_value {Γ : Var → Nat} (σ : Subst Γ) (word : CWord Γ)
    (labels : List Source.SwitchLabel) (length : Nat) :
    chainStart σ (caseTests word labels) (defaultPosition labels length) =
      Source.switchStart labels (word.denote σ) length := by
  rw [chain_start_cases]
  rfl

/-- A chain of decisions that ends in the leaf of the position chosen. -/
def selectTree {Γ : Var → Nat} {β : Type} (branch : Term Γ 1 → β → β → β) (leaf : Nat → β) :
    List (Term Γ 1 × Nat) → Nat → β
  | [], fallback => leaf fallback
  | (condition, position) :: rest, fallback =>
    branch condition (leaf position) (selectTree branch leaf rest fallback)

theorem select_tree_eval {Γ : Var → Nat} {β γ : Type} (σ : Subst Γ)
    (branch : Term Γ 1 → β → β → β) (leaf : Nat → β) (eval : β → γ)
    (decides : ∀ condition yes no, eval (branch condition yes no) =
      if (denoteTerm σ condition).toNat != 0 then eval yes else eval no)
    (tests : List (Term Γ 1 × Nat)) (fallback : Nat) :
    eval (selectTree branch leaf tests fallback) = eval (leaf (chainStart σ tests fallback)) := by
  induction tests with
  | nil => rfl
  | cons test rest ih =>
    obtain ⟨condition, position⟩ := test
    rw [selectTree, decides, chain_start_cons]
    split <;> simp_all

theorem switch_select_frame {Γ : Var → Nat} (locals : LocalStore Γ) (word : CWord Γ)
    (labels : List Source.SwitchLabel) (items : List Source.BlockItem) (arm : Nat → FlowTree Γ)
    (armOk : ∀ q ∈ labels.map (·.position) ++ [items.length],
      FlowDiagram locals (.statement (.compound (items.drop q))) (arm q)) :
    FrameDiagram locals (.switchSelect labels items) word
      (selectTree FlowTree.branch (fun q => (arm q).leaveSwitch) (caseTests word labels)
        (defaultPosition labels items.length)) := by
  intro σ p fid k
  have chosen := select_tree_eval σ FlowTree.branch (fun q => (arm q).leaveSwitch)
    (FlowTree.denote σ) (fun _ _ _ => rfl) (caseTests word labels)
    (defaultPosition labels items.length)
  rw [chosen, chain_start_value, FlowTree.leave_switch_denote]
  have run := armOk (Source.switchStart labels (word.denote σ) items.length)
    (Source.switch_start_mem labels _ _) σ p fid (.switchEnd :: k)
  have dispatch := Source.switch_dispatch_step p (locals.denote σ) k fid labels items (word.denote σ)
  cases result : ((arm (Source.switchStart labels (word.denote σ) items.length)).denote σ).2 with
  | error fault =>
    simp only [result, Except.map] at run ⊢
    obtain ⟨failedK, steps⟩ := run
    exact ⟨failedK, .next dispatch steps⟩
  | ok flow =>
    simp only [result, Except.map] at run ⊢
    exact .next dispatch (run.trans (.next (Source.switch_end_step p _ k fid flow) (.refl _)))

/-- The proof-producing form of the frame diagram: every position that a label can select
needs a diagram of the statements from it on. -/
def switchDiagram {Γ : Var → Nat} (locals : LocalStore Γ) (labels : List Source.SwitchLabel)
    (items : List Source.BlockItem) (word : CWord Γ)
    (arm : (q : Nat) →
      Option {tree : FlowTree Γ // FlowDiagram locals (.statement (.compound (items.drop q))) tree}) :
    Option {tree : FlowTree Γ // FrameDiagram locals (.switchSelect labels items) word tree} :=
  if all : ∀ q ∈ labels.map (·.position) ++ [items.length], (arm q).isSome = true then
    let trees : Nat → FlowTree Γ := fun q =>
      match arm q with
      | some t => t.val
      | none => .value locals .normal
    some ⟨selectTree FlowTree.branch (fun q => (trees q).leaveSwitch) (caseTests word labels)
        (defaultPosition labels items.length),
      switch_select_frame locals word labels items trees (by
        intro q member
        have present := all q member
        cases found : arm q with
        | none => simp [found] at present
        | some t => simpa [trees, found] using t.property)⟩
  else none

end EvoIR.Core.Symbolic
