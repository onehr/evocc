import EvoIR.Term

/-! The compilation checker needs division even though the frozen P0 rewrite
language deliberately excludes it. Keep this separate width-indexed language;
reuse denoteOp for every existing primitive. No P0 operator, rule, eligibility
or proof domain changes. Division's total value is distinct from the ordered
source/target diagnostic guards carried by the surrounding diagram. -/
namespace EvoIR.Core.Symbolic

inductive Term (Γ : Var → Nat) : Nat → Type where
  | var (v : Var) (n : Nat) (h : Γ v = n) : Term Γ n
  | const (n : Nat) (c : BitVec n) : Term Γ n
  | bin (o : BinOp) {n : Nat} (a b : Term Γ n) : Term Γ n
  | cmp (o : CmpOp) {n : Nat} (a b : Term Γ n) : Term Γ 1
  | shift (o : ShOp) {n m : Nat} (a : Term Γ n) (k : Term Γ m) : Term Γ n
  | cast (o : CastOp) {w : Nat} (n : Nat) (a : Term Γ w) : Term Γ n
  | guard (o : GuardOp) {n : Nat} (a b : Term Γ n) : Term Γ 1
  | nonzero {n : Nat} (a : Term Γ n) : Term Γ 1
  | count (signed : Bool) {n m : Nat} (a : Term Γ n) (k : Term Γ m) : Term Γ 1
  | division (signed remainder : Bool) {n : Nat} (a b : Term Γ n) : Term Γ n
  deriving DecidableEq

def divisionBits {n : Nat} (signed remainder : Bool) (a b : BitVec n) : BitVec n :=
  if signed then BitVec.ofInt n (if remainder then a.toInt.tmod b.toInt else a.toInt.tdiv b.toInt)
  else BitVec.ofNat n (if remainder then a.toNat % b.toNat else a.toNat / b.toNat)

def denoteTerm {Γ : Var → Nat} (σ : Subst Γ) : {n : Nat} → Term Γ n → BitVec n
  | _, .var v _ h => h ▸ σ v
  | _, .const _ c => c
  | n, .bin o a b => denoteOp (.bin o n) (denoteTerm σ a, denoteTerm σ b)
  | _, .cmp (n := n) o a b => denoteOp (.cmp o n) (denoteTerm σ a, denoteTerm σ b)
  | n, .shift (m := m) o a k => denoteOp (.shift o n m) (denoteTerm σ a, denoteTerm σ k)
  | n, .cast (w := w) o _ a => denoteOp (.cast o w n) (denoteTerm σ a)
  | _, .guard (n := n) o a b => denoteOp (.guard o n) (denoteTerm σ a, denoteTerm σ b)
  | _, .nonzero (n := n) a => denoteOp (.nonzero n) (denoteTerm σ a)
  | _, .count (n := n) (m := m) s a k => denoteOp (.count s n m) (denoteTerm σ a, denoteTerm σ k)
  | _, .division signed remainder a b => divisionBits signed remainder (denoteTerm σ a) (denoteTerm σ b)

def Term.ofP0 {Γ : Var → Nat} : {n : Nat} → EvoIR.Term Γ n → Term Γ n
  | _, .var v n h => .var v n h
  | _, .const n c => .const n c
  | _, .bin o a b => .bin o (ofP0 a) (ofP0 b)
  | _, .cmp o a b => .cmp o (ofP0 a) (ofP0 b)
  | _, .shift o a k => .shift o (ofP0 a) (ofP0 k)
  | _, .cast o n a => .cast o n (ofP0 a)
  | _, .guard o a b => .guard o (ofP0 a) (ofP0 b)
  | _, .nonzero a => .nonzero (ofP0 a)
  | _, .count s a k => .count s (ofP0 a) (ofP0 k)

theorem denote_cast_same_width (op : CastOp) {n : Nat} (value : BitVec n) :
    denoteOp (.cast op n n) value = value := by
  cases op <;> simp [denoteOp, BitVec.truncate_eq_setWidth]

/-- A zero extension leaves the sign bit clear, so a wider sign extension of it
is the zero extension of the original value. -/
theorem sext_after_zext {v w n : Nat} (inner : v < w) (_ : w ≤ n) (value : BitVec v) :
    denoteOp (.cast .sext w n) (denoteOp (.cast .zext v w) value) =
      denoteOp (.cast .zext v n) value := by
  change BitVec.signExtend n (BitVec.zeroExtend w value) = BitVec.zeroExtend n value
  apply BitVec.eq_of_getLsbD_eq
  intro i hi
  simp only [BitVec.getLsbD_signExtend, BitVec.zeroExtend_eq_setWidth, BitVec.getLsbD_setWidth,
    BitVec.msb_eq_getLsbD_last]
  by_cases small : i < w
  · simp [small, hi]
  · have top : value.getLsbD (w - 1) = false := BitVec.getLsbD_of_ge value (w - 1) (by omega)
    have high : value.getLsbD i = false := BitVec.getLsbD_of_ge value i (by omega)
    simp [small, hi, top, high]

/-- An unsigned conversion is one width change, `setWidth`. Its canonical name
is `trunc` when the width shrinks and `zext` otherwise. -/
def canonicalCast (op : CastOp) (w n : Nat) : CastOp :=
  if op = .sext then .sext else if n < w then .trunc else .zext

theorem denote_canonical_cast (op : CastOp) (w n : Nat) (value : BitVec w) :
    denoteOp (.cast (canonicalCast op w n) w n) value = denoteOp (.cast op w n) value := by
  have same : denoteOp (.cast .trunc w n) value = denoteOp (.cast .zext w n) value := by
    simp [denoteOp, BitVec.truncate_eq_setWidth]
  cases op
  · by_cases shrink : n < w
    · rw [show canonicalCast .zext w n = .trunc by simp [canonicalCast, shrink]]
      exact same
    · rw [show canonicalCast .zext w n = .zext by simp [canonicalCast, shrink]]
  · rw [show canonicalCast .sext w n = .sext by simp [canonicalCast]]
  · by_cases shrink : n < w
    · rw [show canonicalCast .trunc w n = .trunc by simp [canonicalCast, shrink]]
    · rw [show canonicalCast .trunc w n = .zext by simp [canonicalCast, shrink]]
      exact same.symm

/-- A conversion to the same width is dropped, a sign extension of a zero
extension that grows the value is one zero extension, and every other
unsigned conversion has its canonical name. -/
def Term.foldCast {Γ : Var → Nat} (op : CastOp) {w : Nat} (n : Nat) (term : Term Γ w) :
    Term Γ n :=
  if same : w = n then same ▸ term
  else match term with
    | .cast .zext (w := v) _ body =>
      if op = .sext ∧ v < w ∧ w ≤ n then .cast .zext n body
      else .cast (canonicalCast op w n) n term
    | _ => .cast (canonicalCast op w n) n term

theorem Term.fold_cast_sound {Γ : Var → Nat} (σ : Subst Γ)
    (op : CastOp) {w : Nat} (n : Nat) (term : Term Γ w) :
    denoteTerm σ (foldCast op n term) = denoteTerm σ (.cast op n term) := by
  unfold foldCast
  by_cases same : w = n
  · subst same
    simp only [dite_true]
    exact (denote_cast_same_width op _).symm
  · simp only [same, dite_false]
    cases term with
    | cast o m a =>
      cases o with
      | zext =>
        split
        · rename_i v body heq
          cases heq
          split
          · rename_i h
            obtain ⟨rfl, inner, outer⟩ := h
            exact (sext_after_zext inner outer (denoteTerm σ a)).symm
          · exact denote_canonical_cast op _ n _
        · rename_i other
          exact absurd rfl (other _ _)
      | sext => exact denote_canonical_cast op _ n _
      | trunc => exact denote_canonical_cast op _ n _
    | _ => exact denote_canonical_cast op _ n _

/-- Canonicalize literal width conversions in proof diagrams, not input IR. -/
def Term.constantCast {Γ : Var → Nat} (op : CastOp) {w : Nat} (n : Nat) :
    Term Γ w → Term Γ n
  | .const _ bits => .const n (denoteOp (.cast op w n) bits)
  | term => foldCast op n term

theorem Term.constant_cast_sound {Γ : Var → Nat} (σ : Subst Γ)
    (op : CastOp) {w : Nat} (n : Nat) (term : Term Γ w) :
    denoteTerm σ (constantCast op n term) = denoteTerm σ (.cast op n term) := by
  cases term with
  | const => rfl
  | _ => exact fold_cast_sound σ op n _

def Term.foldCasts {Γ : Var → Nat} : {n : Nat} → Term Γ n → Term Γ n
  | _, .var v n h => .var v n h
  | _, .const n c => .const n c
  | _, .bin op a b => .bin op a.foldCasts b.foldCasts
  | _, .cmp op a b => .cmp op a.foldCasts b.foldCasts
  | _, .shift op a k => .shift op a.foldCasts k.foldCasts
  | _, .cast op n a => constantCast op n a.foldCasts
  | _, .guard op a b => .guard op a.foldCasts b.foldCasts
  | _, .nonzero a => .nonzero a.foldCasts
  | _, .count s a k => .count s a.foldCasts k.foldCasts
  | _, .division s r a b => .division s r a.foldCasts b.foldCasts

theorem Term.fold_casts_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat}
    (term : Term Γ n) : denoteTerm σ term.foldCasts = denoteTerm σ term := by
  induction term <;> simp_all only [foldCasts, constant_cast_sound, denoteTerm]

/-- Evaluate only closed diagram terms. No valuation, path fact, or runtime
sample is used; a variable makes the result unknown. This is proof-diagram
normalization, not a change to the source/IR or to the EqSat registry. -/
def Term.constantValue {Γ : Var → Nat} : {n : Nat} → Term Γ n → Option (BitVec n)
  | _, .var .. => none
  | _, .const _ c => some c
  | n, .bin op a b => do return denoteOp (.bin op n) (← a.constantValue, ← b.constantValue)
  | _, .cmp (n := n) op a b => do return denoteOp (.cmp op n) (← a.constantValue, ← b.constantValue)
  | n, .shift (m := m) op a b => do return denoteOp (.shift op n m) (← a.constantValue, ← b.constantValue)
  | n, .cast (w := w) op _ a => do return denoteOp (.cast op w n) (← a.constantValue)
  | _, .guard (n := n) op a b => do return denoteOp (.guard op n) (← a.constantValue, ← b.constantValue)
  | _, .nonzero (n := n) a => do return denoteOp (.nonzero n) (← a.constantValue)
  | _, .count (n := n) (m := m) signed a b => do return denoteOp (.count signed n m) (← a.constantValue, ← b.constantValue)
  | _, .division signed remainder a b => do return divisionBits signed remainder (← a.constantValue) (← b.constantValue)

theorem Term.constant_value_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat}
    (term : Term Γ n) (value : BitVec n) (accepted : term.constantValue = some value) :
    denoteTerm σ term = value := by
  induction term with
  | var => simp [constantValue] at accepted
  | const => exact Option.some.inj accepted
  | bin op a b first second | cmp op a b first second | shift op a b first second
  | guard op a b first second | count signed a b first second | division signed remainder a b first second =>
    cases ha : a.constantValue <;> cases hb : b.constantValue <;>
      simp_all [constantValue, denoteTerm] <;> exact Option.some.inj accepted
  | cast op width a ih | nonzero a ih =>
    cases ha : a.constantValue <;> simp_all [constantValue, denoteTerm] <;> exact Option.some.inj accepted

/-- The width changes first, as the machine levels use them: the normal form of a closed term
is its constant. -/
def Term.foldValue {Γ : Var → Nat} {n : Nat} (term : Term Γ n) : Term Γ n :=
  match term.constantValue with
  | some value => .const n value
  | none => term.foldCasts

theorem Term.fold_value_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat} (term : Term Γ n) :
    denoteTerm σ term.foldValue = denoteTerm σ term := by
  cases known : term.constantValue with
  | none => simp [foldValue, known, fold_casts_sound]
  | some value => simpa [foldValue, known, denoteTerm] using (term.constant_value_sound σ value known).symm

/-- The unsigned counterpart of a comparison, for operands that are not negative. -/
def unsignedOp : CmpOp → CmpOp
  | .slt => .ult
  | .sle => .ule
  | op => op

private theorem zero_extend_to_nat {k n : Nat} (narrower : k < n) (a : BitVec k) :
    (BitVec.zeroExtend n a).toNat = a.toNat := by
  simp only [BitVec.toNat_setWidth]
  exact Nat.mod_eq_of_lt (Nat.lt_of_lt_of_le a.isLt (Nat.pow_le_pow_right (by omega) (by omega)))

private theorem zero_extend_to_int {k n : Nat} (narrower : k < n) (a : BitVec k) :
    (BitVec.zeroExtend n a).toInt = (a.toNat : Int) := by
  have nat := zero_extend_to_nat narrower a
  rw [BitVec.toInt_eq_toNat_of_lt]
  · rw [nat]
  · rw [nat]
    have := a.isLt
    have : 2 ^ k * 2 ≤ 2 ^ n := by
      rw [← Nat.pow_succ]; exact Nat.pow_le_pow_right (by omega) (by omega)
    omega

/-- Two zero extensions from one narrower width compare as the narrow values do, with the unsigned
predicate: an extension from a narrower width leaves the sign bit clear. -/
theorem zero_extended_compare (op : CmpOp) {k n : Nat} (narrower : k < n) (a b : BitVec k) :
    denoteOp (.cmp op n) (BitVec.zeroExtend n a, BitVec.zeroExtend n b) =
      denoteOp (.cmp (unsignedOp op) k) (a, b) := by
  have same : BitVec.zeroExtend n a = BitVec.zeroExtend n b ↔ a = b := by
    rw [← BitVec.toNat_inj, zero_extend_to_nat narrower, zero_extend_to_nat narrower, BitVec.toNat_inj]
  cases op <;> simp only [unsignedOp, denoteOp, BitVec.ult, BitVec.ule, BitVec.slt, BitVec.sle,
    BEq.beq, bne, same, zero_extend_to_int narrower, zero_extend_to_nat narrower,
    Int.ofNat_lt, Int.ofNat_le]

/-- A constant that fits the narrower width is the zero extension of its low bits. -/
theorem fitting_constant_extended {k n : Nat} (narrower : k < n) (c : BitVec n) (fits : c.toNat < 2 ^ k) :
    c = BitVec.zeroExtend n (BitVec.ofNat k c.toNat) := by
  apply BitVec.eq_of_toNat_eq
  rw [zero_extend_to_nat narrower, BitVec.toNat_ofNat, Nat.mod_eq_of_lt fits]

/-- Two sign extensions from one narrower width compare as the narrow values do, except for the
unsigned predicates: an extension keeps the signed value. -/
theorem sign_extended_compare (op : CmpOp) (signed : op ≠ .ult ∧ op ≠ .ule) {k n : Nat}
    (narrower : k < n) (a b : BitVec k) :
    denoteOp (.cmp op n) (BitVec.signExtend n a, BitVec.signExtend n b) =
      denoteOp (.cmp op k) (a, b) := by
  have same : BitVec.signExtend n a = BitVec.signExtend n b ↔ a = b := by
    rw [← BitVec.toInt_inj, BitVec.toInt_signExtend_of_le (by omega),
      BitVec.toInt_signExtend_of_le (by omega), BitVec.toInt_inj]
  cases op <;> simp only [ne_eq, not_true_eq_false, false_and, and_false] at signed <;>
    simp only [denoteOp, BitVec.slt, BitVec.sle, BEq.beq, bne, same,
      BitVec.toInt_signExtend_of_le (show k ≤ n by omega)]

/-- The same with a constant that the extension holds. -/
theorem zero_extended_constant_compare (op : CmpOp) {k n : Nat} (narrower : k < n)
    (a : BitVec k) (c : BitVec n) (fits : c.toNat < 2 ^ k) :
    denoteOp (.cmp op n) (BitVec.zeroExtend n a, c) =
      denoteOp (.cmp (unsignedOp op) k) (a, BitVec.ofNat k c.toNat) := by
  rw [← zero_extended_compare op narrower, ← fitting_constant_extended narrower c fits]

/-- The same with the constant first. -/
theorem constant_zero_extended_compare (op : CmpOp) {k n : Nat} (narrower : k < n)
    (c : BitVec n) (b : BitVec k) (fits : c.toNat < 2 ^ k) :
    denoteOp (.cmp op n) (c, BitVec.zeroExtend n b) =
      denoteOp (.cmp (unsignedOp op) k) (BitVec.ofNat k c.toNat, b) := by
  rw [← zero_extended_compare op narrower, ← fitting_constant_extended narrower c fits]

/-- The same with a constant that is the sign extension of its low bits. -/
theorem sign_extended_constant_compare (op : CmpOp) (signed : op ≠ .ult ∧ op ≠ .ule) {k n : Nat}
    (narrower : k < n) (a : BitVec k) (c : BitVec n)
    (extended : c = BitVec.signExtend n (BitVec.truncate k c)) :
    denoteOp (.cmp op n) (BitVec.signExtend n a, c) =
      denoteOp (.cmp op k) (a, BitVec.truncate k c) := by
  rw [← sign_extended_compare op signed narrower, ← extended]

/-- The same with the constant first. -/
theorem constant_sign_extended_compare (op : CmpOp) (signed : op ≠ .ult ∧ op ≠ .ule) {k n : Nat}
    (narrower : k < n) (c : BitVec n) (b : BitVec k)
    (extended : c = BitVec.signExtend n (BitVec.truncate k c)) :
    denoteOp (.cmp op n) (c, BitVec.signExtend n b) =
      denoteOp (.cmp op k) (BitVec.truncate k c, b) := by
  rw [← sign_extended_compare op signed narrower, ← extended]

/-- The compare of two extended operands, or of an extended operand and a constant that
the extension holds, is the compare of the narrow values. This is how the selection tests a
narrow value: it extends the register, and EvoIR compares at the narrow width. Zero
extensions use the unsigned predicates, because the extended values are not negative. C
promotes the operand to `int` before it tests it, so the source needs the same rule. -/
def liftCompare {Γ : Var → Nat} {n : Nat} (op : CmpOp) (left right : Term Γ n) : Term Γ 1 :=
  match left, right with
  | .cast .zext (w := k) _ a, .cast .zext (w := m) _ b =>
    if same : m = k ∧ k < n then .cmp (unsignedOp op) a (same.1 ▸ b) else .cmp op left right
  | .cast .zext (w := k) _ a, .const _ c =>
    if k < n ∧ c.toNat < 2 ^ k then
      .cmp (unsignedOp op) a (.const k (BitVec.ofNat k c.toNat))
    else .cmp op left right
  | .const _ c, .cast .zext (w := k) _ b =>
    if k < n ∧ c.toNat < 2 ^ k then
      .cmp (unsignedOp op) (.const k (BitVec.ofNat k c.toNat)) b
    else .cmp op left right
  | .cast .sext (w := k) _ a, .cast .sext (w := m) _ b =>
    if same : m = k ∧ k < n ∧ op ≠ .ult ∧ op ≠ .ule then .cmp op a (same.1 ▸ b)
    else .cmp op left right
  | .cast .sext (w := k) _ a, .const _ c =>
    if k < n ∧ (op ≠ .ult ∧ op ≠ .ule) ∧ c = BitVec.signExtend n (BitVec.truncate k c) then
      .cmp op a (.const k (BitVec.truncate k c))
    else .cmp op left right
  | .const _ c, .cast .sext (w := k) _ b =>
    if k < n ∧ (op ≠ .ult ∧ op ≠ .ule) ∧ c = BitVec.signExtend n (BitVec.truncate k c) then
      .cmp op (.const k (BitVec.truncate k c)) b
    else .cmp op left right
  | _, _ => .cmp op left right

theorem lift_compare_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat} (op : CmpOp)
    (left right : Term Γ n) :
    denoteTerm σ (liftCompare op left right) = denoteTerm σ (.cmp op left right) := by
  unfold liftCompare
  split
  · rename_i k a m b
    split
    · rename_i same
      obtain ⟨rfl, narrower⟩ := same
      simp only [denoteTerm]
      exact (zero_extended_compare op narrower _ _).symm
    · rfl
  · rename_i k a c
    split
    · rename_i fits
      simp only [denoteTerm]
      exact (zero_extended_constant_compare op fits.1 _ c fits.2).symm
    · rfl
  · rename_i c k b
    split
    · rename_i fits
      simp only [denoteTerm]
      exact (constant_zero_extended_compare op fits.1 c _ fits.2).symm
    · rfl
  · rename_i k a m b
    split
    · rename_i same
      obtain ⟨rfl, narrower, signed⟩ := same
      simp only [denoteTerm]
      exact (sign_extended_compare op signed narrower _ _).symm
    · rfl
  · rename_i k a c
    split
    · rename_i fits
      simp only [denoteTerm]
      exact (sign_extended_constant_compare op fits.2.1 fits.1 _ c fits.2.2).symm
    · rfl
  · rename_i c k b
    split
    · rename_i fits
      simp only [denoteTerm]
      exact (constant_sign_extended_compare op fits.2.1 fits.1 c _ fits.2.2).symm
    · rfl
  · rfl

/-- Lift a compare again while the result is a compare. The source compares the promoted operands,
`cmp eq (zext 32 (sext 16 b)) 0`, and EvoIR compares the narrow value, whose own extension the
rule lifts once more: `cmp eq b 0`. -/
def liftCompareStar {Γ : Var → Nat} : Nat → {n : Nat} → CmpOp → Term Γ n → Term Γ n → Term Γ 1
  | 0, _, op, left, right => .cmp op left right
  | fuel + 1, _, op, left, right =>
    match liftCompare op left right with
    | .cmp op' left' right' => liftCompareStar fuel op' left' right'
    | other => other

theorem lift_compare_star_sound {Γ : Var → Nat} (σ : Subst Γ) :
    ∀ (fuel : Nat) {n : Nat} (op : CmpOp) (left right : Term Γ n),
    denoteTerm σ (liftCompareStar fuel op left right) = denoteTerm σ (.cmp op left right)
  | 0, _, op, left, right => rfl
  | fuel + 1, n, op, left, right => by
    have step := lift_compare_sound σ op left right
    unfold liftCompareStar
    cases h : liftCompare op left right with
    | cmp op' left' right' =>
      rw [h] at step
      simp only []
      rw [lift_compare_star_sound σ fuel op' left' right']
      exact step
    | var v n h' => rw [h] at step; exact step
    | const n c => rw [h] at step; exact step
    | bin o a b => rw [h] at step; exact step
    | shift o a k => rw [h] at step; exact step
    | cast o n a => rw [h] at step; exact step
    | guard o a b => rw [h] at step; exact step
    | nonzero a => rw [h] at step; exact step
    | count s a k => rw [h] at step; exact step
    | division s r a b => rw [h] at step; exact step

/-- The test `x != 0` of a one-bit value is the value. -/
def Term.bitTest {Γ : Var → Nat} : Term Γ 1 → Term Γ 1
  | .cmp .ne (n := m) a (.const _ c) =>
    if h : m = 1 ∧ c = 0 then h.1 ▸ a else .cmp .ne a (.const m c)
  | term => term

theorem one_bit_test (x : BitVec 1) : BitVec.ofBool (x != 0) = x := by
  have bound := x.isLt
  have alternatives : x = 0#1 ∨ x = 1#1 := by
    have : x.toNat = 0 ∨ x.toNat = 1 := by omega
    rcases this with h | h
    · left; exact BitVec.eq_of_toNat_eq h
    · right; exact BitVec.eq_of_toNat_eq h
  rcases alternatives with rfl | rfl <;> rfl

theorem Term.bit_test_sound {Γ : Var → Nat} (σ : Subst Γ) (term : Term Γ 1) :
    denoteTerm σ term.bitTest = denoteTerm σ term := by
  unfold Term.bitTest
  split
  · rename_i m a c
    split
    · rename_i h
      obtain ⟨rfl, rfl⟩ := h
      simp only [denoteTerm, denoteOp]
      exact (one_bit_test _).symm
    · rfl
  · rfl

/-- Lift the compares of a term, from the leaves up. A `_Bool` converts from an `int` by `x != 0`
(C11 6.3.1.2) and EvoIR keeps the one-bit value, so a one-bit value is its own test. -/
def Term.liftCompares {Γ : Var → Nat} : {n : Nat} → Term Γ n → Term Γ n
  | _, .var v n h => .var v n h
  | _, .const n c => .const n c
  | _, .bin op a b => .bin op a.liftCompares b.liftCompares
  | _, .cmp op a b => (liftCompareStar 4 op a.liftCompares b.liftCompares).bitTest
  | _, .shift op a k => .shift op a.liftCompares k.liftCompares
  | _, .cast op n a => .cast op n a.liftCompares
  | _, .guard op a b => .guard op a.liftCompares b.liftCompares
  | _, .nonzero a => .nonzero a.liftCompares
  | _, .count s a k => .count s a.liftCompares k.liftCompares
  | _, .division s r a b => .division s r a.liftCompares b.liftCompares

theorem Term.lift_compares_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat} (term : Term Γ n) :
    denoteTerm σ term.liftCompares = denoteTerm σ term := by
  induction term <;> simp_all only [liftCompares, Term.bit_test_sound, lift_compare_star_sound, denoteTerm]

/-- A zero extension that is cut back to `n ≤ w` bits is the width change of the original
value to `n` bits, whether `n` is above or below the original width. -/
theorem trunc_after_zext {v w n : Nat} (shorter : n ≤ w) (value : BitVec v) :
    denoteOp (.cast .trunc w n) (denoteOp (.cast .zext v w) value) =
      denoteOp (.cast (canonicalCast .zext v n) v n) value := by
  rw [denote_canonical_cast]
  change (value.setWidth w).setWidth n = value.setWidth n
  exact BitVec.setWidth_setWidth_of_le value shorter

/-- A truncation of a zero extension is the width change of the original value. C converts a
comparison (an `int`) to a narrow type by this pair, and EvoIR extends the one-bit value to the
narrow width at once. -/
def Term.truncCast {Γ : Var → Nat} {w : Nat} (n : Nat) (term : Term Γ w) : Term Γ n :=
  match term with
  | .cast .zext (w := v) _ body =>
    if n < w then
      if keep : v = n then keep ▸ body else .cast (canonicalCast .zext v n) n body
    else .cast .trunc n term
  | _ => .cast .trunc n term

theorem Term.trunc_cast_sound {Γ : Var → Nat} (σ : Subst Γ) {w : Nat} (n : Nat) (term : Term Γ w) :
    denoteTerm σ (term.truncCast n) = denoteTerm σ (.cast .trunc n term) := by
  unfold truncCast
  split
  · rename_i v body
    split
    · rename_i narrower
      split
      · rename_i keep
        subst keep
        simp only [denoteTerm]
        rw [trunc_after_zext (Nat.le_of_lt narrower) (denoteTerm σ body)]
        exact (denote_cast_same_width _ _).symm
      · simp only [denoteTerm]
        exact (trunc_after_zext (Nat.le_of_lt narrower) (denoteTerm σ body)).symm
    · rfl
  · rfl

/-- The truncation of a zero extension is the width change of the original value. -/
def Term.finishCast {Γ : Var → Nat} {n : Nat} : Term Γ n → Term Γ n
  | .cast .trunc (w := m) _ inner => inner.truncCast n
  | term => term

theorem Term.finish_cast_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat} (term : Term Γ n) :
    denoteTerm σ term.finishCast = denoteTerm σ term := by
  unfold finishCast
  split
  · rename_i m inner
    exact trunc_cast_sound σ n inner
  · rfl

/-- The old fold of each conversion, and then the truncation of a zero extension, in one pass from
the leaves up. The sign extension of the original value and the truncation of the zero extension
can each need the other's result, as in `trunc 16 (sext 32 (trunc 8 (zext 32 b)))`. -/
def Term.foldWidths {Γ : Var → Nat} : {n : Nat} → Term Γ n → Term Γ n
  | _, .var v n h => .var v n h
  | _, .const n c => .const n c
  | _, .bin op a b => .bin op a.foldWidths b.foldWidths
  | _, .cmp op a b => .cmp op a.foldWidths b.foldWidths
  | _, .shift op a k => .shift op a.foldWidths k.foldWidths
  | n, .cast op _ a => (constantCast op n a.foldWidths).finishCast
  | _, .guard op a b => .guard op a.foldWidths b.foldWidths
  | _, .nonzero a => .nonzero a.foldWidths
  | _, .count s a k => .count s a.foldWidths k.foldWidths
  | _, .division s r a b => .division s r a.foldWidths b.foldWidths

theorem Term.fold_widths_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat} (term : Term Γ n) :
    denoteTerm σ term.foldWidths = denoteTerm σ term := by
  induction term <;>
    simp_all only [foldWidths, finish_cast_sound, constant_cast_sound, denoteTerm]

/-- Fold every closed subterm to its constant, from the leaves up. The source spells a constant
that C computes (`(_Bool)0` is `0 != 0`) and EvoIR spells the constant itself. -/
def Term.foldClosed {Γ : Var → Nat} : {n : Nat} → Term Γ n → Term Γ n
  | n, term =>
    match term.constantValue with
    | some value => .const n value
    | none =>
      match term with
      | .var v n h => .var v n h
      | .const n c => .const n c
      | .bin op a b => .bin op a.foldClosed b.foldClosed
      | .cmp op a b => .cmp op a.foldClosed b.foldClosed
      | .shift op a k => .shift op a.foldClosed k.foldClosed
      | .cast op n a => .cast op n a.foldClosed
      | .guard op a b => .guard op a.foldClosed b.foldClosed
      | .nonzero a => .nonzero a.foldClosed
      | .count s a k => .count s a.foldClosed k.foldClosed
      | .division s r a b => .division s r a.foldClosed b.foldClosed

theorem Term.fold_closed_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat} (term : Term Γ n) :
    denoteTerm σ term.foldClosed = denoteTerm σ term := by
  induction term with
  | var v n h => simp [foldClosed, constantValue]
  | const n c => simp [foldClosed, constantValue]
  | bin op a b first second | cmp op a b first second | shift op a b first second
  | guard op a b first second | count signed a b first second
  | division signed remainder a b first second =>
    unfold foldClosed
    split
    · rename_i value known
      simp only [denoteTerm]
      rw [← denoteTerm]
      exact (Term.constant_value_sound σ _ value known).symm
    · simp only [denoteTerm, first, second]
  | cast op width a ih | nonzero a ih =>
    unfold foldClosed
    split
    · rename_i value known
      simp only [denoteTerm]
      rw [← denoteTerm]
      exact (Term.constant_value_sound σ _ value known).symm
    · simp only [denoteTerm, ih]

/-- The normal form of the source-to-EvoIR comparisons. The machine levels keep `foldCasts`
(`foldValue`): their second normalizer pass reads the shape that it leaves. A pair of terms with
equal folded forms has equal normal forms here too, so no pair that was equal stays unequal. -/
def Term.normalizeCasts {Γ : Var → Nat} {n : Nat} (term : Term Γ n) : Term Γ n :=
  term.foldCasts.foldWidths.liftCompares.foldWidths.foldClosed

theorem Term.normalize_casts_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat}
    (term : Term Γ n) : denoteTerm σ term.normalizeCasts = denoteTerm σ term := by
  rw [normalizeCasts, fold_closed_sound, fold_widths_sound, lift_compares_sound, fold_widths_sound,
    fold_casts_sound]

def Term.normalizeValue {Γ : Var → Nat} {n : Nat} (term : Term Γ n) : Term Γ n :=
  match term.constantValue with
  | some value => .const n value
  | none => term.normalizeCasts

theorem Term.normalize_value_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat} (term : Term Γ n) :
    denoteTerm σ term.normalizeValue = denoteTerm σ term := by
  cases known : term.constantValue with
  | none => simp [normalizeValue, known, normalize_casts_sound]
  | some value => simpa [normalizeValue, known, denoteTerm] using (term.constant_value_sound σ value known).symm

theorem Term.of_p0_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat} (term : EvoIR.Term Γ n) :
    denoteTerm σ (ofP0 term) = EvoIR.denoteTerm σ term := by
  induction term <;> simp_all [ofP0, denoteTerm, EvoIR.denoteTerm]

end EvoIR.Core.Symbolic
