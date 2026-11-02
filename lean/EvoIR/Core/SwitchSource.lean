import EvoIR.Core.FlowTree

/-! The dispatch of a `switch` (C11 6.8.4.2). The machine runs the statements of the body from
the first `case` label whose constant, converted to the promoted type of the selector, equals
the selector; else from the `default` label; else it runs none. A `break` leaves the `switch`.
The symbolic form is a chain of tests on the selector word, in label order: an equality test
for a `case` label, and one range test for a run of stacked labels with consecutive constants,
as the lowering joins them. Its leaves are the statements from the chosen label on. -/
namespace EvoIR.Core.Source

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

/-- The selector has its integer promotion before the labels see it (C11 6.8.4.2p5). -/
theorem switch_dispatch_step (p : Program) (locals : Locals) (k : List Frame) (fid : Nat)
    (labels : List SwitchLabel) (items : List BlockItem) (v : Value) :
    Step p ⟨.value v, locals, .switchSelect labels items :: k, fid⟩
      ⟨.statement (.compound
          (items.drop (switchStart labels (v.cast v.type.promote) items.length))), locals,
        .switchEnd :: k, fid⟩ := by
  simp only [Step, step, resumeValue]

theorem switch_end_step (p : Program) (locals : Locals) (k : List Frame) (fid : Nat)
    (flow : Flow) :
    Step p ⟨.flow flow, locals, .switchEnd :: k, fid⟩ ⟨.flow flow.leaveSwitch, locals, k, fid⟩ := by
  cases flow <;> rfl

/-- The constant of a `case` label, converted to `type`. -/
def caseBits (type t : IntType) (bits : Nat) : BitVec type.width :=
  ((Value.ofNat t bits).cast type).bits

/-- The labels after `last` that continue a run of stacked `case` labels with consecutive
constants, once converted to `type`: how many they are, and the last constant. The lowering joins
such a run into one range test. -/
def caseRun (type : IntType) (position : Nat) (last : BitVec type.width) :
    List SwitchLabel → Nat × BitVec type.width
  | ⟨.case t bits, p⟩ :: rest =>
    if p = position ∧ (Value.mk type (caseBits type t bits)).number = (Value.mk type last).number + 1 then
      ((caseRun type position (caseBits type t bits) rest).1 + 1,
        (caseRun type position (caseBits type t bits) rest).2)
    else (0, last)
  | _ => (0, last)

private theorem bits_eq_iff_number (type : IntType) (x y : BitVec type.width) :
    (x == y) = true ↔ (Value.mk type x).number = (Value.mk type y).number := by
  cases signed : type.signed <;>
    simp [Value.number, signed, BitVec.toInt_inj, Int.natCast_inj, BitVec.toNat_inj, beq_iff_eq]

theorem case_matches_number (t : IntType) (bits : Nat) (v : Value) :
    (Label.case t bits).matches v = true ↔
      v.number = (Value.mk v.type (caseBits v.type t bits)).number :=
  bits_eq_iff_number v.type v.bits _

theorem case_run_spec (type : IntType) (position : Nat) (v : Value) (typed : v.type = type) :
    ∀ (labels : List SwitchLabel) (last : BitVec type.width),
      (Value.mk type (caseRun type position last labels).2).number =
        (Value.mk type last).number + (caseRun type position last labels).1 ∧
      (∀ l ∈ labels.take (caseRun type position last labels).1, l.position = position) ∧
      ((labels.take (caseRun type position last labels).1).any (·.label.matches v) = true ↔
        (Value.mk type last).number < v.number ∧
          v.number ≤ (Value.mk type (caseRun type position last labels).2).number) := by
  subst typed
  intro labels
  induction labels with
  | nil => intro last; simp [caseRun]
  | cons l rest ih =>
    intro last
    obtain ⟨label, p⟩ := l
    cases label with
    | «default» => simp [caseRun]
    | «case» t bits =>
      by_cases step : p = position ∧
          (Value.mk v.type (caseBits v.type t bits)).number = (Value.mk v.type last).number + 1
      · obtain ⟨count, positions, matched⟩ := ih (caseBits v.type t bits)
        have head := case_matches_number t bits v
        simp only [caseRun]
        rw [if_pos step]
        simp only [List.take_succ_cons, List.any_cons, Bool.or_eq_true, List.mem_cons,
          forall_eq_or_imp]
        refine ⟨by omega, ⟨step.1, positions⟩, ?_⟩
        rw [head, matched]
        omega
      · simp [caseRun, step]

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

/-- The test that a run of `case` labels selects the word: the lowering joins stacked labels
with consecutive constants into one range test (`first <= word && word <= last`). -/
def rangeCondition {Γ : Var → Nat} (type : Source.IntType) (term : Term Γ type.width)
    (first last : BitVec type.width) : Term Γ 1 :=
  .bin .and (Comparison.predicate type.signed .le (.const type.width first) term)
    (Comparison.predicate type.signed .le term (.const type.width last))

/-- The tests of the `case` labels in order, each with the position that it selects. A run of
stacked labels with consecutive constants is one range test. The fuel is the number of labels. -/
def caseTestsFuel {Γ : Var → Nat} (word : CWord Γ) :
    Nat → List Source.SwitchLabel → List (Term Γ 1 × Nat)
  | 0, _ => []
  | _ + 1, [] => []
  | fuel + 1, ⟨.default, _⟩ :: rest => caseTestsFuel word fuel rest
  | fuel + 1, ⟨.case t bits, position⟩ :: rest =>
    ((if (Source.caseRun word.type position (Source.caseBits word.type t bits) rest).1 = 0 then
        caseCondition word.type word.term t bits
      else rangeCondition word.type word.term (Source.caseBits word.type t bits)
        (Source.caseRun word.type position (Source.caseBits word.type t bits) rest).2), position) ::
      caseTestsFuel word fuel
        (rest.drop (Source.caseRun word.type position (Source.caseBits word.type t bits) rest).1)

/-- The tests run on the selector word after its integer promotion. -/
def caseTests {Γ : Var → Nat} (word : CWord Γ) (labels : List Source.SwitchLabel) :
    List (Term Γ 1 × Nat) :=
  caseTestsFuel (word.cast word.type.promote) labels.length labels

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

theorem range_condition_sound {Γ : Var → Nat} (σ : Subst Γ) (word : CWord Γ)
    (first last : BitVec word.type.width) :
    ((denoteTerm σ (rangeCondition word.type word.term first last)).toNat != 0) =
      decide ((Source.Value.mk word.type first).number ≤ (word.denote σ).number ∧
        (word.denote σ).number ≤ (Source.Value.mk word.type last).number) := by
  have low := comparison_predicate_sound σ .le word.type (.const word.type.width first) word.term
  have high := comparison_predicate_sound σ .le word.type word.term (.const word.type.width last)
  have key (b : Bool) : (b.toNat != 0) = b := by cases b <;> rfl
  simp [rangeCondition, denoteTerm, denoteOp, low, high, Comparison.math, CWord.denote,
    BitVec.ofBool_and_ofBool, key]
  rfl

private theorem range_iff (a n g c : Int) (hg : g = a + c) (hc : 0 ≤ c) (M R : Prop)
    (hM : M ↔ n = a) (hR : R ↔ a < n ∧ n ≤ g) : (a ≤ n ∧ n ≤ g) ↔ (M ∨ R) := by
  rw [hM, hR]
  omega

private theorem find_position_split (M : Source.SwitchLabel → Bool) (position fallback : Nat)
    (tail : List Source.SwitchLabel) :
    ∀ run : List Source.SwitchLabel, (∀ l ∈ run, l.position = position) →
      (match (run ++ tail).find? M with | some l => l.position | none => fallback) =
        if run.any M = true then position else
          match tail.find? M with | some l => l.position | none => fallback := by
  intro run
  induction run with
  | nil => intro _; simp
  | cons x xs ih =>
    intro positions
    have head : x.position = position := positions x (by simp)
    have rest := ih (fun l member => positions l (List.mem_cons_of_mem x member))
    cases hx : M x
    · simpa [List.find?_cons, List.any_cons, hx] using rest
    · simp [List.find?_cons, List.any_cons, hx, head]

private theorem combine (c H R : Prop) [Decidable c] [Decidable H] [Decidable R] (P T : Nat)
    (h : c ↔ H ∨ R) : (if c then P else T) = (if H then P else if R then P else T) := by
  by_cases hH : H
  · simp [hH, h.mpr (Or.inl hH)]
  · by_cases hR : R
    · simp [hH, hR, h.mpr (Or.inr hR)]
    · have : ¬ c := fun hc => (h.mp hc).elim hH hR
      simp [this, hH, hR]

theorem chain_start_cases {Γ : Var → Nat} (σ : Subst Γ) (word : CWord Γ) (fallback : Nat) :
    ∀ (fuel : Nat) (labels : List Source.SwitchLabel), labels.length ≤ fuel →
      chainStart σ (caseTestsFuel word fuel labels) fallback =
        match labels.find? (·.label.matches (word.denote σ)) with
        | some l => l.position
        | none => fallback := by
  intro fuel
  induction fuel with
  | zero =>
    intro labels bound
    cases labels with
    | nil => simp [caseTestsFuel, chainStart]
    | cons _ _ => simp at bound
  | succ fuel ih =>
    intro labels bound
    cases labels with
    | nil => simp [caseTestsFuel, chainStart]
    | cons l rest =>
      obtain ⟨label, position⟩ := l
      have restBound : rest.length ≤ fuel := by simpa using bound
      cases label with
      | «default» =>
        simp [caseTestsFuel, Source.Label.matches, ih rest restBound]
      | «case» t bits =>
        obtain ⟨count, positions, matched⟩ := Source.case_run_spec word.type position
          (word.denote σ) rfl rest (Source.caseBits word.type t bits)
        have headIff := Source.case_matches_number t bits (word.denote σ)
        have tail := ih (rest.drop (Source.caseRun word.type position (Source.caseBits word.type t bits) rest).1)
          (by simp only [List.length_drop]; omega)
        have split := find_position_split (fun l => l.label.matches (word.denote σ)) position fallback
          (rest.drop (Source.caseRun word.type position (Source.caseBits word.type t bits) rest).1)
          (rest.take (Source.caseRun word.type position (Source.caseBits word.type t bits) rest).1)
          positions
        rw [List.take_append_drop] at split
        simp only [caseTestsFuel]
        rw [chain_start_cons, tail]
        generalize Source.caseRun word.type position (Source.caseBits word.type t bits) rest = run
          at count positions matched tail split ⊢
        have condIff : ((denoteTerm σ (if run.1 = 0 then caseCondition word.type word.term t bits
              else rangeCondition word.type word.term (Source.caseBits word.type t bits) run.2)).toNat
                != 0) = true ↔
            ((Source.Label.case t bits).matches (word.denote σ) = true ∨
              (rest.take run.1).any (·.label.matches (word.denote σ)) = true) := by
          by_cases single : run.1 = 0
          · simp [single, case_condition_sound]
          · simp only [single, ↓reduceIte, range_condition_sound, decide_eq_true_eq]
            exact range_iff _ _ (Source.Value.mk word.type run.2).number run.1 count
              (Int.natCast_nonneg _) _ _ headIff matched
        rw [List.find?_cons]
        rw [combine _ _ _ _ _ condIff]
        cases hH : (Source.Label.case t bits).matches (word.denote σ)
        · simp only [Bool.false_eq_true, ↓reduceIte]
          exact split.symm
        · simp

theorem chain_start_value {Γ : Var → Nat} (σ : Subst Γ) (word : CWord Γ)
    (labels : List Source.SwitchLabel) (length : Nat) :
    chainStart σ (caseTests word labels) (defaultPosition labels length) =
      Source.switchStart labels ((word.denote σ).cast (word.denote σ).type.promote) length := by
  rw [caseTests, chain_start_cases σ (word.cast word.type.promote) _ labels.length labels
    (Nat.le_refl _), cast_sound]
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
  have run := armOk (Source.switchStart labels ((word.denote σ).cast (word.denote σ).type.promote)
      items.length) (Source.switch_start_mem labels _ _) σ p fid (.switchEnd :: k)
  have dispatch := Source.switch_dispatch_step p (locals.denote σ) k fid labels items (word.denote σ)
  cases result : ((arm (Source.switchStart labels
      ((word.denote σ).cast (word.denote σ).type.promote) items.length)).denote σ).2 with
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
