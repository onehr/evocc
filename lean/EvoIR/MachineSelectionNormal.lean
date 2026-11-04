import EvoIR.MachineSelectionConvert
import EvoIR.Core.PathCondition

/-!
Semantic normalization of proof diagrams only. The input/output snapshots
stay frozen. Total division values are normalized independently from their
ordered diagnostic guards; count checks are not dropped or globally assumed.
-/
namespace EvoIR.Core.Symbolic.MachineSelection

theorem mask_low_bits {n : Nat} (value : BitVec n) (count : Nat) :
    value &&& (BitVec.allOnes count).setWidth n = (value.setWidth count).setWidth n := by
  apply BitVec.eq_of_getLsbD_eq
  intro bit bound
  simp [BitVec.getLsbD_and, BitVec.getLsbD_setWidth, BitVec.getLsbD_allOnes,
    bound, Bool.and_comm]

/-- A low-bit mask is a representation conversion, not an assumed range
fact. Search only proposes its width; the exact bit-vector equality is
checked before applying the universally proved conversion law. -/
def lowMaskWidth {n : Nat} (mask : BitVec n) :
    Option {count : Nat // mask = (BitVec.allOnes count).setWidth n} := do
  let found : {count // (List.range (n+1)).find?
      (fun count => mask == (BitVec.allOnes count).setWidth n) = some count} ←
    match found : (List.range (n+1)).find?
        (fun count => mask == (BitVec.allOnes count).setWidth n) with
    | none => none
    | some count => some ⟨count, found⟩
  return ⟨found.val, by simpa only [beq_iff_eq] using List.find?_some found.property⟩

def simplifyBinary {Γ : Var → Nat} {n : Nat} (op : BinOp) (left right : Term Γ n) : Term Γ n :=
  match op, right with
  | .and, .const _ mask =>
    match lowMaskWidth mask with
    | some count => simplifyCast .zext n (simplifyCast .trunc count.val left)
    | none => .bin op left right
  | _, _ => .bin op left right

theorem simplify_binary_sound {Γ : Var → Nat} {n : Nat} (σ : Subst Γ)
    (op : BinOp) (left right : Term Γ n) :
    denoteTerm σ (simplifyBinary op left right) = denoteTerm σ (.bin op left right) := by
  cases op <;> cases right <;> try rfl
  rename_i mask
  simp only [simplifyBinary]
  split
  · rename_i count found
    simp only [simplify_cast_sound, denoteTerm, denoteOp, Op.res,
      BitVec.zeroExtend_eq_setWidth, BitVec.truncate_eq_setWidth]
    exact (mask_low_bits (denoteTerm σ left) count.val).symm.trans
      (congrArg (fun mask => denoteTerm σ left &&& mask) count.property.symm)
  · rfl

def isConstant {Γ : Var → Nat} {n : Nat} : Term Γ n → Bool
  | .const .. => true
  | _ => false

def commutative : BinOp → Bool
  | .sub => false
  | _ => true

theorem swap_binary_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat} (op : BinOp)
    (commutes : commutative op = true) (a b : Term Γ n) :
    denoteTerm σ (.bin op b a) = denoteTerm σ (.bin op a b) := by
  cases op
  · exact BitVec.add_comm _ _
  · simp [commutative] at commutes
  · exact BitVec.mul_comm _ _
  · exact BitVec.and_comm _ _
  · exact BitVec.or_comm _ _
  · exact BitVec.xor_comm _ _

/-- The selection puts an immediate second, so it commutes the operands of an
operation that allows it. Terms that differ only in that order are equal. -/
def orderedBinary {Γ : Var → Nat} {n : Nat} (op : BinOp) (left right : Term Γ n) : Term Γ n :=
  match left, right with
  -- The selection may swap two constants, so the operation of two constants has its value.
  | .const _ a, .const _ b => .const n (denoteOp (.bin op n) (a, b))
  | _, _ =>
    if commutative op && isConstant left && !isConstant right then simplifyBinary op right left
    else simplifyBinary op left right

theorem ordered_binary_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat}
    (op : BinOp) (left right : Term Γ n) :
    denoteTerm σ (orderedBinary op left right) = denoteTerm σ (.bin op left right) := by
  unfold orderedBinary
  split
  · rfl
  · split
    · rename_i h
      simp only [Bool.and_eq_true] at h
      rw [simplify_binary_sound]
      exact swap_binary_sound σ op h.1.1 _ _
    · exact simplify_binary_sound σ op left right

def symmetric : CmpOp → Bool
  | .eq | .ne => true
  | _ => false

/-- The same order for the comparisons that do not depend on it. -/
def orderedCompare {Γ : Var → Nat} {n : Nat} (op : CmpOp) (left right : Term Γ n) : Term Γ 1 :=
  if symmetric op && isConstant left && !isConstant right then .cmp op right left
  else .cmp op left right

theorem ordered_compare_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat}
    (op : CmpOp) (left right : Term Γ n) :
    denoteTerm σ (orderedCompare op left right) = denoteTerm σ (.cmp op left right) := by
  unfold orderedCompare
  split
  · rename_i h
    simp only [Bool.and_eq_true] at h
    cases op
    · simp only [denoteTerm, denoteOp]
      rw [BEq.comm]
    · simp only [denoteTerm, denoteOp, bne]
      rw [BEq.comm]
    all_goals simp [symmetric] at h
  · rfl

/-- The machine masks the count of a shift to five or six bits, and EvoIR decodes
it at its own width. A constant count has the same value at every width, so the
terms of the two sides take one width for it. -/
def wideCount {Γ : Var → Nat} {n m : Nat} (op : ShOp) (a : Term Γ n) (count : Term Γ m) :
    Term Γ n :=
  match count with
  | .const _ c =>
    if c.toNat < 2^64 then .shift op a (.const 64 (BitVec.ofNat 64 c.toNat))
    else .shift op a count
  | _ => .shift op a count

theorem wide_count_sound {Γ : Var → Nat} (σ : Subst Γ) {n m : Nat} (op : ShOp)
    (a : Term Γ n) (count : Term Γ m) :
    denoteTerm σ (wideCount op a count) = denoteTerm σ (.shift op a count) := by
  unfold wideCount
  split
  · split
    · rename_i c bound
      cases op <;> simp only [denoteTerm, denoteOp, BitVec.toNat_ofNat, Nat.mod_eq_of_lt bound]
    · rfl
  · rfl

def scalarNormal {Γ : Var → Nat} : {n : Nat} → Term Γ n → Term Γ n
  | _, .var v n h => .var v n h
  | _, .const n c => .const n c
  | _, .bin op a b => orderedBinary op (scalarNormal a) (scalarNormal b)
  | _, .cmp op a b => orderedCompare op (scalarNormal a) (scalarNormal b)
  | _, .shift op a b => wideCount op (scalarNormal a) (scalarNormal b)
  | _, .cast op n a => simplifyCast op n (scalarNormal a)
  | _, .guard (n := n) op a b =>
    let x := scalarNormal a
    let y := scalarNormal b
    match op with
    | .divRem =>
      if 0 < n then .bin .or (.cmp .ne x (.const n (BitVec.intMin n)))
        (.cmp .ne y (.const n (BitVec.allOnes n)))
      else .guard op x y
    | _ => .guard op x y
  | _, .nonzero (n := n) a => .cmp .ne (scalarNormal a) (.const n 0)
  | _, .count (n := n) (m := m) signed a b =>
    let x := scalarNormal a
    let y := scalarNormal b
    if signed then
      if 0 < m ∧ n ≤ 2^(m-1) then .cmp .ult y (.const m (BitVec.ofNat m n))
      else .count signed x y
    else if n < 2^m then .cmp .ult y (.const m (BitVec.ofNat m n))
      else .count signed x y
  | _, .division signed remainder a b =>
    let x := scalarNormal a
    let y := scalarNormal b
    if remainder then .bin .sub x (.bin .mul (.division signed false x y) y)
    else .division signed false x y

theorem scalar_normal_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat} (term : Term Γ n) :
    denoteTerm σ (scalarNormal term) = denoteTerm σ term := by
  induction term with
  | var | const => rfl
  | bin => simp_all only [scalarNormal, ordered_binary_sound, denoteTerm]
  | cmp => simp_all only [scalarNormal, ordered_compare_sound, denoteTerm]
  | shift => simp_all only [scalarNormal, wide_count_sound, denoteTerm]
  | cast op width a ih => simp only [scalarNormal, simplify_cast_sound, denoteTerm, ih]
  | nonzero a ih =>
    simp only [scalarNormal, denoteTerm, ih]
    exact (EvoIR.Machine.Selection.nonzero_as_comparison _).symm
  | @guard op n a b first second =>
    cases op <;> simp only [scalarNormal, denoteTerm, first, second]
    split
    · rename_i positive
      simp only [denoteTerm, first, second]
      exact (EvoIR.Machine.Selection.division_guard_as_disjunction _ _ positive).symm
    · simp only [denoteTerm, first, second]
  | @count signed n m a b first second =>
    cases signed <;> simp only [scalarNormal, Bool.false_eq_true, ↓reduceIte]
    · split
      · rename_i bound
        simp only [denoteTerm, second]
        exact (EvoIR.Machine.Selection.count_unsigned_as_comparison
          (denoteTerm σ a) (denoteTerm σ b) bound).symm
      · simp only [denoteTerm, first, second]
    · split
      · rename_i bound
        simp only [denoteTerm, second]
        exact (EvoIR.Machine.Selection.count_signed_as_comparison
          (denoteTerm σ a) (denoteTerm σ b) bound.1 bound.2).symm
      · simp only [denoteTerm, first, second]
  | @division signed remainder n a b first second =>
    cases remainder <;> simp only [scalarNormal, Bool.false_eq_true, ↓reduceIte,
      denoteTerm, first, second]
    cases signed
    · exact (EvoIR.Machine.Selection.unsigned_remainder_identity _ _).symm
    · exact (EvoIR.Machine.Selection.signed_remainder_identity _ _).symm

def canonical {Γ : Var → Nat} {n : Nat} (term : Term Γ n) : Term Γ n :=
  (scalarNormal term).foldValue

theorem canonical_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat} (term : Term Γ n) :
    denoteTerm σ (canonical term) = denoteTerm σ term := by
  rw [canonical, Term.fold_value_sound, scalar_normal_sound]

/-- The bitwise operators. Each result bit reads only the same bit of the
two operands. -/
def bitwiseOp : BinOp → Bool
  | .and | .or | .xor => true
  | .add | .sub | .mul => false

/-- Zero extension and truncation both denote `setWidth`. -/
theorem cast_set_width (op : CastOp) (notSigned : op ≠ .sext) {w : Nat} (n : Nat)
    (value : BitVec w) : denoteOp (.cast op w n) value = value.setWidth n := by
  cases op <;> simp_all [denoteOp, BitVec.truncate_eq_setWidth]

/-- A width change commutes with a bitwise operator. The law holds for every
pair of widths, so it needs no width fact. -/
theorem set_width_bitwise (op : BinOp) (bitwise : bitwiseOp op = true)
    {k : Nat} (n : Nat) (a b : BitVec k) :
    denoteOp (.bin op n) (a.setWidth n, b.setWidth n) =
      (denoteOp (.bin op k) (a, b)).setWidth n := by
  cases op <;> simp only [bitwiseOp, Bool.false_eq_true] at bitwise <;>
    simp only [denoteOp, Op.res, BitVec.setWidth_and, BitVec.setWidth_or, BitVec.setWidth_xor]

/-- A bitwise operator over two unsigned width changes from one width becomes
one unsigned width change of the operator at that width. For example, the
32-bit OR of two zero-extended one-bit comparisons becomes the zero-extended
one-bit OR. Other shapes stay unchanged. -/
def liftBitwise {Γ : Var → Nat} {n : Nat} (op : BinOp) (left right : Term Γ n) : Term Γ n :=
  match left, right with
  | .cast (w := k) first _ a, .cast (w := m) second _ b =>
    if same : bitwiseOp op = true ∧ first ≠ .sext ∧ second ≠ .sext ∧ m = k then
      simplifyCast .zext n (.bin op a (same.2.2.2 ▸ b))
    else .bin op left right
  | _, _ => .bin op left right

theorem lift_bitwise_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat} (op : BinOp)
    (left right : Term Γ n) :
    denoteTerm σ (liftBitwise op left right) = denoteTerm σ (.bin op left right) := by
  unfold liftBitwise
  split
  · rename_i first k a second m b
    split
    · rename_i same
      obtain ⟨bitwise, firstUnsigned, secondUnsigned, rfl⟩ := same
      rw [simplify_cast_sound]
      simp only [denoteTerm, cast_set_width first firstUnsigned,
        cast_set_width second secondUnsigned, set_width_bitwise op bitwise,
        cast_set_width CastOp.zext (by decide), Op.res]
    · rfl
  · rfl

/-- Apply `liftBitwise` and `liftCompare` at every operator node and compose each width
change again. -/
def liftCasts {Γ : Var → Nat} : {n : Nat} → Term Γ n → Term Γ n
  | _, .var v n h => .var v n h
  | _, .const n c => .const n c
  | _, .bin op a b => liftBitwise op (liftCasts a) (liftCasts b)
  | _, .cmp op a b => liftCompare op (liftCasts a) (liftCasts b)
  | _, .shift op a b => .shift op (liftCasts a) (liftCasts b)
  | _, .cast op n a => simplifyCast op n (liftCasts a)
  | _, .guard op a b => .guard op (liftCasts a) (liftCasts b)
  | _, .nonzero a => .nonzero (liftCasts a)
  | _, .count s a b => .count s (liftCasts a) (liftCasts b)
  | _, .division s r a b => .division s r (liftCasts a) (liftCasts b)

theorem lift_casts_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat} (term : Term Γ n) :
    denoteTerm σ (liftCasts term) = denoteTerm σ term := by
  induction term <;> simp_all only [liftCasts, lift_bitwise_sound, lift_compare_sound,
    simplify_cast_sound, denoteTerm]

/-- An upper bound on the significant bits of a term: its value is below `2 ^ termBits`. A
constant has the bits of its value, an `and` the fewer bits of its operands, an `or` and an `xor`
the more, and a width change at most the new width. Every other term has its width. -/
def termBits {Γ : Var → Nat} : {n : Nat} → Term Γ n → Nat
  | _, .const _ c => c.toNat.log2 + 1
  | _, .bin .and a b => min (termBits a) (termBits b)
  | _, .bin .or a b => max (termBits a) (termBits b)
  | _, .bin .xor a b => max (termBits a) (termBits b)
  | n, .cast .zext _ a => min n (termBits a)
  | n, .cast .trunc _ a => min n (termBits a)
  | n, .var .. => n
  | n, .bin .add _ _ => n
  | n, .bin .sub _ _ => n
  | n, .bin .mul _ _ => n
  | _, .cmp .. => 1
  | n, .shift .. => n
  | n, .cast .sext _ _ => n
  | _, .guard .. => 1
  | _, .nonzero _ => 1
  | _, .count .. => 1
  | n, .division .. => n

private theorem lt_two_pow_min {x a b : Nat} (ha : x < 2 ^ a) (hb : x < 2 ^ b) :
    x < 2 ^ min a b := by
  rcases Nat.le_total a b with h | h
  · rw [Nat.min_eq_left h]; exact ha
  · rw [Nat.min_eq_right h]; exact hb

private theorem lt_two_pow_of_le {x a b : Nat} (h : a ≤ b) (hx : x < 2 ^ a) : x < 2 ^ b :=
  Nat.lt_of_lt_of_le hx (Nat.pow_le_pow_right (by decide) h)

theorem term_bits_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat} (term : Term Γ n) :
    (denoteTerm σ term).toNat < 2 ^ termBits term := by
  induction term with
  | var v n h => exact (denoteTerm σ (.var v n h)).isLt
  | const n c => simpa only [denoteTerm, termBits] using Nat.lt_log2_self (n := c.toNat)
  | bin o a b ihA ihB =>
    cases o
    · exact (denoteTerm σ (.bin .add a b)).isLt
    · exact (denoteTerm σ (.bin .sub a b)).isLt
    · exact (denoteTerm σ (.bin .mul a b)).isLt
    · simp only [termBits, denoteTerm, denoteOp, BitVec.toNat_and]
      exact lt_two_pow_min (Nat.lt_of_le_of_lt Nat.and_le_left ihA)
        (Nat.lt_of_le_of_lt Nat.and_le_right ihB)
    · simp only [termBits, denoteTerm, denoteOp, BitVec.toNat_or]
      exact Nat.or_lt_two_pow (lt_two_pow_of_le (Nat.le_max_left _ _) ihA)
        (lt_two_pow_of_le (Nat.le_max_right _ _) ihB)
    · simp only [termBits, denoteTerm, denoteOp, BitVec.toNat_xor]
      exact Nat.xor_lt_two_pow (lt_two_pow_of_le (Nat.le_max_left _ _) ihA)
        (lt_two_pow_of_le (Nat.le_max_right _ _) ihB)
  | cmp o a b _ _ => exact (denoteTerm σ (.cmp o a b)).isLt
  | shift o a k _ _ => exact (denoteTerm σ (.shift o a k)).isLt
  | cast o n a ih =>
    cases o
    · simp only [termBits, denoteTerm, denoteOp, BitVec.zeroExtend_eq_setWidth,
        BitVec.toNat_setWidth]
      exact lt_two_pow_min (Nat.mod_lt _ (Nat.two_pow_pos n))
        (Nat.lt_of_le_of_lt (Nat.mod_le _ _) ih)
    · exact (denoteTerm σ (.cast .sext n a)).isLt
    · simp only [termBits, denoteTerm, denoteOp, BitVec.truncate_eq_setWidth,
        BitVec.toNat_setWidth]
      exact lt_two_pow_min (Nat.mod_lt _ (Nat.two_pow_pos n))
        (Nat.lt_of_le_of_lt (Nat.mod_le _ _) ih)
  | guard o a b _ _ => exact (denoteTerm σ (.guard o a b)).isLt
  | nonzero a _ => exact (denoteTerm σ (.nonzero a)).isLt
  | count s a k _ _ => exact (denoteTerm σ (.count s a k)).isLt
  | division s r a b _ _ => exact (denoteTerm σ (.division s r a b)).isLt

/-- A width change of a truncation of `body` is the width change of `body` when `body` has no
bit above the truncation: the truncation cuts nothing. The compiler keeps the 32-bit result of
`2 & x` in a register, and EvoIR truncates it to the 8 bits of a `char`. -/
def dropTrip {Γ : Var → Nat} (op : CastOp) {w : Nat} (n : Nat) (term : Term Γ w) : Term Γ n :=
  match term with
  | .cast .trunc k body =>
    if op ≠ .sext ∧ termBits body ≤ k then Term.foldCast .zext n body else .cast op n term
  | _ => .cast op n term

theorem set_width_set_width_of_lt {m k n : Nat} (x : BitVec m) (small : x.toNat < 2 ^ k) :
    (x.setWidth k).setWidth n = x.setWidth n := by
  apply BitVec.eq_of_toNat_eq
  simp only [BitVec.toNat_setWidth]
  rw [Nat.mod_eq_of_lt small]

theorem drop_trip_sound {Γ : Var → Nat} (σ : Subst Γ) (op : CastOp) {w : Nat} (n : Nat)
    (term : Term Γ w) : denoteTerm σ (dropTrip op n term) = denoteTerm σ (.cast op n term) := by
  cases term with
  | cast o _ body =>
    cases o with
    | trunc =>
      by_cases keep : op ≠ .sext ∧ termBits body ≤ w
      · simp only [dropTrip]
        rw [if_pos keep, Term.fold_cast_sound]
        have bound : (denoteTerm σ body).toNat < 2 ^ w :=
          Nat.lt_of_lt_of_le (term_bits_sound σ body) (Nat.pow_le_pow_right (by decide) keep.2)
        simp only [denoteTerm]
        rw [cast_set_width op keep.1, cast_set_width .zext (by decide),
          cast_set_width .trunc (by decide), set_width_set_width_of_lt _ bound]
      · simp only [dropTrip]
        rw [if_neg keep]
    | zext => simp only [dropTrip]
    | sext => simp only [dropTrip]
  | _ => simp only [dropTrip]

/-- The unsigned tests. They depend on the numbers of their operands only. -/
def unsignedTest : CmpOp → Bool
  | .eq | .ne | .ult | .ule => true
  | .slt | .sle => false

theorem unsigned_test_set_width {m n : Nat} (op : CmpOp) (test : unsignedTest op = true) (small : m ≤ n)
    (x : BitVec n) (c : BitVec m) (fits : x.toNat < 2 ^ m) :
    denoteOp (.cmp op n) (x, c.setWidth n) = denoteOp (.cmp op m) (x.setWidth m, c) := by
  have lowX : (x.setWidth m).toNat = x.toNat := by
    rw [BitVec.toNat_setWidth]; exact Nat.mod_eq_of_lt fits
  have lowC : (c.setWidth n).toNat = c.toNat := by
    rw [BitVec.toNat_setWidth]
    exact Nat.mod_eq_of_lt (Nat.lt_of_lt_of_le c.isLt (Nat.pow_le_pow_right (by decide) small))
  have same : (x == BitVec.setWidth n c) = (BitVec.setWidth m x == c) := by
    apply Bool.eq_iff_iff.mpr
    simp only [beq_iff_eq, BitVec.toNat_eq, lowX, lowC]
  cases op <;> simp only [unsignedTest, Bool.false_eq_true] at test <;>
    simp only [denoteOp, BitVec.ult, BitVec.ule, bne, same, lowX, lowC]

/-- A compare of the truncation of `x` with a constant is the compare of `x` with the constant
when `x` has no bit above the truncation. -/
def dropCompare {Γ : Var → Nat} (op : CmpOp) {m : Nat} (a b : Term Γ m) : Term Γ 1 :=
  match a, b with
  | .cast .trunc (w := n) _ x, .const _ c =>
    if unsignedTest op = true ∧ m ≤ n ∧ termBits x ≤ m then .cmp op x (.const n (c.setWidth n))
    else .cmp op a b
  | _, _ => .cmp op a b

theorem drop_compare_sound {Γ : Var → Nat} (σ : Subst Γ) (op : CmpOp) {m : Nat} (a b : Term Γ m) :
    denoteTerm σ (dropCompare op a b) = denoteTerm σ (.cmp op a b) := by
  cases a with
  | @cast o n _ x =>
    cases o with
    | trunc =>
      cases b with
      | const _ c =>
        by_cases keep : unsignedTest op = true ∧ m ≤ n ∧ termBits x ≤ m
        · simp only [dropCompare]
          rw [if_pos keep]
          have fits : (denoteTerm σ x).toNat < 2 ^ m :=
            Nat.lt_of_lt_of_le (term_bits_sound σ x) (Nat.pow_le_pow_right (by decide) keep.2.2)
          simp only [denoteTerm, denoteOp, BitVec.truncate_eq_setWidth] at *
          exact unsigned_test_set_width op keep.1 keep.2.1 _ c fits
        · simp only [dropCompare]
          rw [if_neg keep]
      | _ => simp only [dropCompare]
    | zext => simp only [dropCompare]
    | sext => simp only [dropCompare]
  | _ => simp only [dropCompare]

/-- Drop each truncation that cuts nothing, from the leaves up, also in the operands of a compare
with a constant. -/
def dropTrips {Γ : Var → Nat} : {n : Nat} → Term Γ n → Term Γ n
  | _, .var v n h => .var v n h
  | _, .const n c => .const n c
  | _, .bin op a b => .bin op (dropTrips a) (dropTrips b)
  | _, .cmp op a b => dropCompare op (dropTrips a) (dropTrips b)
  | _, .shift op a k => .shift op (dropTrips a) (dropTrips k)
  | n, .cast op _ a => dropTrip op n (dropTrips a)
  | _, .guard op a b => .guard op (dropTrips a) (dropTrips b)
  | _, .nonzero a => .nonzero (dropTrips a)
  | _, .count s a k => .count s (dropTrips a) (dropTrips k)
  | _, .division s r a b => .division s r (dropTrips a) (dropTrips b)

theorem drop_trips_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat} (term : Term Γ n) :
    denoteTerm σ (dropTrips term) = denoteTerm σ term := by
  induction term <;> simp_all only [dropTrips, drop_trip_sound, drop_compare_sound, denoteTerm]

/-- Equal canonical terms are equal. If the canonical terms differ, a second
proved pass lifts width changes out of bitwise operators and compares again.
If these differ too, a third pass folds the closed subterms first: the source spells a
constant that C computes (`(_Bool)(short)32766` is a compare of 16-bit constants), and the
selection compares the registers that hold the constants. It also lifts each compare as far
as it goes: the selection compares `zext 32 (sext 16 b)` and EvoIR compares `sext 16 b`, which
lifts once more. A fourth pass drops a truncation that cuts no bit: the register holds `2 & x`
at 32 bits and EvoIR truncates it to 8, or tests the 16-bit truncation of `x & 128` against zero. Each pass runs only after the earlier ones fail, so
every pair that an earlier pass accepts stays accepted. -/
def checkTerm {Γ : Var → Nat} {n : Nat} (source target : Term Γ n) :
    Option (PLift (∀ σ, denoteTerm σ source = denoteTerm σ target)) :=
  if same : canonical source = canonical target then some ⟨by
    intro σ
    exact (canonical_sound σ source).symm.trans
      ((congrArg (denoteTerm σ) same).trans (canonical_sound σ target))⟩
  else if lifted : liftCasts (canonical source) = liftCasts (canonical target) then some ⟨by
    intro σ
    have equal := congrArg (denoteTerm σ) lifted
    rw [lift_casts_sound, lift_casts_sound, canonical_sound, canonical_sound] at equal
    exact equal⟩
  else if folded : (liftCasts (canonical source).foldClosed).liftCompares =
      (liftCasts (canonical target).foldClosed).liftCompares then some ⟨by
    intro σ
    have equal := congrArg (denoteTerm σ) folded
    rw [Term.lift_compares_sound, Term.lift_compares_sound, lift_casts_sound, lift_casts_sound,
      Term.fold_closed_sound, Term.fold_closed_sound, canonical_sound, canonical_sound] at equal
    exact equal⟩
  else if dropped : canonical (dropTrips ((liftCasts (canonical source).foldClosed).liftCompares)) =
      canonical (dropTrips ((liftCasts (canonical target).foldClosed).liftCompares)) then some ⟨by
    intro σ
    have equal := congrArg (denoteTerm σ) dropped
    rw [canonical_sound, canonical_sound, drop_trips_sound, drop_trips_sound,
      Term.lift_compares_sound, Term.lift_compares_sound, lift_casts_sound, lift_casts_sound,
      Term.fold_closed_sound, Term.fold_closed_sound, canonical_sound, canonical_sound] at equal
    exact equal⟩
  else none

def checkWord {Γ : Var → Nat} (source : Word Γ) (target : WordExpr Γ) :
    Option (PLift (∀ σ, target.denote σ = (denoteTerm σ source.2).setWidth 64)) := do
  let quoted ← wordDiagram target
  let matched ← checkTerm quoted.val (encode source.2)
  return ⟨by
    intro σ
    exact (quoted.property σ).symm.trans ((matched.down σ).trans (encode_sound σ source.2))⟩

def checkFlag {Γ : Var → Nat} (source : Term Γ 1) (flags : FlagExpr Γ)
    (cond : EvoIR.Machine.Cond) : Option (PLift (∀ σ,
      EvoIR.Machine.condition (flags.denote σ) cond = .ok ((denoteTerm σ source).getLsbD 0))) := do
  let quoted ← flagDiagram flags cond
  let matched ← checkTerm source quoted.val
  return ⟨by
    intro σ
    rw [flag_truth_sound, ← quoted.property σ, ← matched.down σ]⟩

end EvoIR.Core.Symbolic.MachineSelection
