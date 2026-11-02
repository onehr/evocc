import EvoIR.Core.SymbolicInstruction
import EvoIR.Core.ScalarCorrectness

/-! Typed source values supply independently justified expectations for target
fragments. Source integer rank and signedness are retained even when two ranks
have the same representation width. This is not yet an expression/CFG checker. -/
namespace EvoIR.Core.Symbolic

structure CWord (Γ : Var → Nat) where
  type : Source.IntType
  term : Term Γ type.width

def CWord.denote {Γ : Var → Nat} (σ : Subst Γ) (v : CWord Γ) : Source.Value :=
  ⟨v.type, denoteTerm σ v.term⟩

def CWord.word {Γ : Var → Nat} (v : CWord Γ) : Word Γ := ⟨v.type.width, v.term⟩

/-- The value conversion of C between two integer widths: a width change by the
signedness of the source (C11 6.3.1.3). It is not the conversion to `_Bool`. -/
def Term.convert {Γ : Var → Nat} (signed : Bool) {w : Nat} (n : Nat) (term : Term Γ w) : Term Γ n :=
  if same : w = n then same ▸ term
  else if w < n then .cast (if signed then .sext else .zext) n term
  else .cast .trunc n term

theorem Term.convert_sound {Γ : Var → Nat} (σ : Subst Γ) (signed : Bool) {w : Nat} (n : Nat)
    (term : Term Γ w) :
    denoteTerm σ (Term.convert signed n term) =
      BitVec.ofInt n (if signed then (denoteTerm σ term).toInt
        else ((denoteTerm σ term).toNat : Int)) := by
  have signedRep (x : BitVec w) : BitVec.ofInt n x.toInt = x.signExtend n := rfl
  have unsignedRep (x : BitVec w) : BitVec.ofInt n (x.toNat : Int) = x.setWidth n := by
    rw [BitVec.ofInt_natCast, BitVec.ofNat_toNat]
  unfold Term.convert
  by_cases same : w = n
  · subst same
    cases signed <;> simp [signedRep, unsignedRep]
  · by_cases narrower : w < n
    · cases signed <;>
        simp [same, narrower, denoteOp, signedRep, unsignedRep]
    · have shrink : n ≤ w := by omega
      cases signed <;>
        simp [same, narrower, denoteOp, signedRep, unsignedRep,
          BitVec.truncate_eq_setWidth, BitVec.signExtend_eq_setWidth_of_le _ shrink]

/-- A conversion to `_Bool` is `value != 0` (C11 6.3.1.2). Any other conversion is
`Term.convert`, so a conversion to a `_Bool` from `_Bool` is the value itself. -/
def CWord.cast {Γ : Var → Nat} (t : Source.IntType) (v : CWord Γ) : CWord Γ :=
  ⟨t, if toBool : t = .bool ∧ v.type ≠ .bool then
      toBool.1 ▸ Term.cmp .ne v.term (.const v.type.width 0)
    else Term.convert v.type.signed t.width v.term⟩

theorem of_bool_ne_zero {w : Nat} (x : BitVec w) :
    BitVec.ofBool (x != 0) = BitVec.ofNat 1 (if x.toNat != 0 then 1 else 0) := by
  by_cases h : x = 0
  · subst h
    simp
  · have nonzero : x.toNat ≠ 0 := fun e => h (BitVec.eq_of_toNat_eq (by simpa using e))
    have unequal : (x != 0) = true := bne_iff_ne.mpr h
    rw [unequal]
    simp [nonzero]


theorem cast_sound {Γ : Var → Nat} (σ : Subst Γ) (t : Source.IntType) (v : CWord Γ) :
    (v.cast t).denote σ = (v.denote σ).cast t := by
  rcases v with ⟨sourceType, term⟩
  unfold CWord.cast
  by_cases toBool : t = .bool ∧ sourceType ≠ .bool
  · obtain ⟨rfl, narrow⟩ := toBool
    simp only [CWord.denote, narrow, ne_eq, not_false_eq_true, and_self, ↓reduceDIte, denoteTerm,
      denoteOp, Source.Value.cast, Source.Value.truth, ↓reduceIte]
    exact congrArg (Source.Value.mk .bool) (of_bool_ne_zero (denoteTerm σ term))
  · simp only [toBool, ↓reduceDIte, CWord.denote, Term.convert_sound]
    by_cases isBool : t = .bool
    · subst isBool
      by_cases source : sourceType = .bool
      · subst source
        have same : Source.Value.cast .bool ⟨.bool, denoteTerm σ term⟩ = ⟨.bool, denoteTerm σ term⟩ :=
          Source.value_cast_self ⟨.bool, denoteTerm σ term⟩
        rw [same]
        simp [BitVec.ofInt_natCast, Source.IntType.signed, Source.IntType.width]
      · exact absurd ⟨rfl, source⟩ toBool
    · simp only [Source.Value.cast, isBool, ↓reduceIte, Source.Value.number]

def arithmetic {Γ : Var → Nat} (op : SignedArithmetic) (a b : CWord Γ) :
    List (Guard Γ) × CWord Γ :=
  let t := Source.usualType a.type b.type
  let x := (a.cast t).term
  let y := (b.cast t).term
  (if t.signed then [⟨.signedOverflow, .guard op.guard x y⟩] else [],
    ⟨t, .bin op.op x y⟩)

theorem typed_arithmetic_trace (op : SignedArithmetic) (t : Source.IntType)
    (promoted : t.promote = t) (x y : BitVec t.width) :
    Source.binaryValue (Source.arithmeticSourceOp op) ⟨t, x⟩ ⟨t, y⟩ =
      (if t.signed then
        if (denoteOp (.guard op.guard t.width) (x, y)).toNat == 0 then
          .error (.diagnostic 3004)
        else .ok ⟨t, denoteOp (.bin op.op t.width) (x, y)⟩
      else .ok ⟨t, denoteOp (.bin op.op t.width) (x, y)⟩) := by
  have normal (a b : Source.Value) :
      Source.binaryValue (Source.arithmeticSourceOp op) a b =
        Source.arithmeticResult (Source.usualType a.type b.type)
          (op.math (a.cast (Source.usualType a.type b.type)).number
            (b.cast (Source.usualType a.type b.type)).number) false := by
    cases op <;> rfl
  rw [normal, Source.usualType_self_promoted t promoted, Source.value_cast_self ⟨t, x⟩,
    Source.value_cast_self ⟨t, y⟩]
  have guardValue : denoteOp (.guard op.guard t.width) (x, y) =
      BitVec.ofBool (decide (signedRepresentable t.width (op.math x.toInt y.toInt))) := by
    cases op <;> rfl
  cases signed : t.signed with
  | true =>
    simp only [Source.arithmeticResult, Source.Value.number, signed,
      ↓reduceIte, Bool.not_false, Bool.true_and, Bool.not_eq_true', decide_eq_false_iff_not,
      guardValue]
    by_cases safe : signedRepresentable t.width (op.math x.toInt y.toInt)
    · simp [safe, Source.Value.ofInt, arithmetic_representation]
    · simp [safe]
  | false =>
    simp only [Source.arithmeticResult, Source.Value.number, signed, Bool.false_eq_true,
      ↓reduceIte, Bool.false_and]
    have representation : BitVec.ofInt t.width (op.math (↑x.toNat) (↑y.toNat)) =
        denoteOp (.bin op.op t.width) (x, y) := by
      cases op <;> simp [SignedArithmetic.math, SignedArithmetic.op, denoteOp,
        Int.sub_eq_add_neg, BitVec.ofInt_add, BitVec.ofInt_mul,
        BitVec.ofInt_neg, BitVec.sub_eq_add_neg]
    exact congrArg Except.ok (congrArg (Source.Value.mk t) representation)

theorem arithmetic_promote (op : SignedArithmetic) (a b : Source.Value) :
    Source.binaryValue (Source.arithmeticSourceOp op) a b =
      Source.binaryValue (Source.arithmeticSourceOp op)
        (a.cast (Source.usualType a.type b.type)) (b.cast (Source.usualType a.type b.type)) := by
  have normal (a b : Source.Value) :
      Source.binaryValue (Source.arithmeticSourceOp op) a b =
        Source.arithmeticResult (Source.usualType a.type b.type)
          (op.math (a.cast (Source.usualType a.type b.type)).number
            (b.cast (Source.usualType a.type b.type)).number) false := by
    cases op <;> rfl
  rw [normal, normal]
  simp only [Source.Value.cast_type,
    Source.usualType_self_promoted _ (Source.usualType_promoted a.type b.type)]
  have castAgain (v : Source.Value) (t : Source.IntType) : (v.cast t).cast t = v.cast t :=
    Source.cast_cast t v
  rw [castAgain, castAgain]

theorem arithmetic_sound {Γ : Var → Nat} (σ : Subst Γ)
    (op : SignedArithmetic) (a b : CWord Γ) :
    (do guards σ (arithmetic op a b).1; return (arithmetic op a b).2.denote σ) =
      Source.binaryValue (Source.arithmeticSourceOp op) (a.denote σ) (b.denote σ) := by
  let t := Source.usualType a.type b.type
  rw [arithmetic_promote op (a.denote σ) (b.denote σ)]
  change _ = Source.binaryValue (Source.arithmeticSourceOp op)
    ((a.denote σ).cast t) ((b.denote σ).cast t)
  rw [← cast_sound σ t a, ← cast_sound σ t b]
  change _ = Source.binaryValue (Source.arithmeticSourceOp op)
    ⟨t, denoteTerm σ (a.cast t).term⟩ ⟨t, denoteTerm σ (b.cast t).term⟩
  rw [typed_arithmetic_trace op t (Source.usualType_promoted a.type b.type)]
  simp only [arithmetic, CWord.denote, denoteTerm]
  split <;> simp_all [guards, denoteTerm, t, IR.Reason.code,
    bind, Except.bind, pure, Except.pure]
  split <;> split at * <;> simp_all
  all_goals assumption

def sourceValueIR (value : Source.Value) : IR.Value := .bits value.type.width value.bits

/-- Each operand has its integer promotion (C11 6.5.7p3). The result has the type of the
promoted left operand, and the count is checked against the width of that operand. -/
def shift {Γ : Var → Nat} (left : Bool) (a b : CWord Γ) :
    List (Guard Γ) × CWord Γ :=
  let a := a.cast a.type.promote
  let b := b.cast b.type.promote
  ([⟨.invalidShiftCount, .count b.type.signed a.term b.term⟩],
    ⟨a.type, .shift (if left then .shl else if a.type.signed then .ashr else .lshr)
      a.term b.term⟩)

private theorem number_toNat (v : Source.Value) (nonnegative : 0 ≤ v.number) :
    v.number.toNat = v.bits.toNat := by
  unfold Source.Value.number at nonnegative ⊢
  split at *
  · have same := BitVec.toInt_eq_toNat_of_lt
      (BitVec.toInt_pos_iff.mp nonnegative)
    simp [same]
  · simp_all

theorem shift_sound {Γ : Var → Nat} (σ : Subst Γ) (left : Bool) (a b : CWord Γ)
    (admitted : left = false ∨ a.type.promote.signed = false) :
    (do guards σ (shift left a b).1; return (shift left a b).2.denote σ) =
      Source.binaryValue (if left then .shl else .shr) (a.denote σ) (b.denote σ) := by
  -- The shifted operand `c` and the count `d` are the promotions of `a` and `b`.
  obtain ⟨c, hc⟩ : ∃ c, c = a.cast a.type.promote := ⟨_, rfl⟩
  obtain ⟨d, hd⟩ : ∃ d, d = b.cast b.type.promote := ⟨_, rfl⟩
  have number : (d.denote σ).number = (b.denote σ).number := by
    rw [hd, cast_sound]
    exact Source.promote_number (b.denote σ)
  have source : Source.binaryValue (if left then .shl else .shr) (a.denote σ) (b.denote σ) =
      Source.shiftValue (if left then .shl else .shr) (c.denote σ) (d.denote σ) := by
    have same (op : Source.Binary) (x : Source.Value) :
        Source.shiftValue op x (d.denote σ) = Source.shiftValue op x (b.denote σ) := by
      simp only [Source.shiftValue, number]
    rw [hc, cast_sound, same]
    cases left <;> rfl
  have promoted : c.type = a.type.promote := by rw [hc]; rfl
  have shifted : shift left a b = ([⟨.invalidShiftCount, .count d.type.signed c.term d.term⟩],
      ⟨c.type, .shift (if left then .shl else if c.type.signed then .ashr else .lshr)
        c.term d.term⟩) := by
    subst hc hd
    rfl
  rw [source, shifted]
  have admittedC : left = false ∨ c.type.signed = false := by rwa [promoted]
  clear source shifted hc hd promoted number
  have countValue : denoteTerm σ (Term.count d.type.signed c.term d.term) =
      BitVec.ofBool (decide (0 ≤ (d.denote σ).number ∧
        (d.denote σ).number < (c.type.width : Int))) := by
    simp only [denoteTerm, Source.Value.number, CWord.denote]
    cases d.type.signed <;> simp [denoteOp]
  have trace : guards σ [⟨.invalidShiftCount, .count d.type.signed c.term d.term⟩] =
      if 0 ≤ (d.denote σ).number ∧ (d.denote σ).number < (c.type.width : Int)
      then .ok () else .error (.diagnostic 3005) := by
    simp only [guards, countValue]
    split <;> simp_all [IR.Reason.code]
  rw [trace]
  by_cases valid : 0 ≤ (d.denote σ).number ∧ (d.denote σ).number < (c.type.width : Int)
  · have count := number_toNat (d.denote σ) valid.1
    have lower := Int.not_lt.mpr valid.1
    have upper := Int.not_le.mpr valid.2
    simp only [CWord.denote] at count lower upper
    simp only [valid, bind, Except.bind]
    cases left <;> cases signed : c.type.signed <;>
      simp_all only [Bool.false_eq_true, Bool.true_eq_false, or_false, true_or, ↓reduceIte]
    all_goals simp [Source.shiftValue, lower, upper, count, signed,
      CWord.denote, denoteOp, pure, Except.pure]
    all_goals rfl
  · have invalid : (d.denote σ).number < 0 ∨
        (c.type.width : Int) ≤ (d.denote σ).number := by omega
    simp only [valid, ↓reduceIte, bind, Except.bind]
    simp only [CWord.denote] at invalid
    cases left <;> simp [Source.shiftValue, CWord.denote, invalid,
      throw, throwThe, MonadExceptOf.throw, bind, Except.bind]

/-- A two-sided arithmetic check: the source operation chooses its promotion,
overflow trace and result term; the target is the supplied instruction list.
This does not assume the Rust lowering emitted a prescribed textual spelling. -/
def checkArithmetic {Γ : Var → Nat} (op : SignedArithmetic) (a b : CWord Γ)
    (scope : Scope Γ) (code : List IR.Instruction) (output : Nat) : Bool :=
  checkFragment scope code [output] (arithmetic op a b).1 [(arithmetic op a b).2.word]

theorem arithmetic_fragment_sound {Γ : Var → Nat} (σ : Subst Γ) (ρ : Nat → IR.Value)
    (owner : Nat) (op : SignedArithmetic) (a b : CWord Γ) (scope : Scope Γ)
    (code : List IR.Instruction) (output : Nat)
    (accepted : checkArithmetic op a b scope code output = true) :
    (do let values ← concreteInstructions owner (scope.denote σ ρ) code
        [output].mapM (IR.lookup values)) =
      (do let value ← Source.binaryValue (Source.arithmeticSourceOp op) (a.denote σ) (b.denote σ)
          return [sourceValueIR value]) := by
  rw [fragment_sound σ ρ owner scope code [output]
    (arithmetic op a b).1 [(arithmetic op a b).2.word] accepted]
  rw [← arithmetic_sound σ op a b]
  cases guards σ (arithmetic op a b).1 <;> rfl

end EvoIR.Core.Symbolic
