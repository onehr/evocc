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
  (scalarNormal term).normalizeValue

theorem canonical_sound {Γ : Var → Nat} (σ : Subst Γ) {n : Nat} (term : Term Γ n) :
    denoteTerm σ (canonical term) = denoteTerm σ term := by
  rw [canonical, Term.normalize_value_sound, scalar_normal_sound]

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
extensions use the unsigned predicates, because the extended values are not negative. -/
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

/-- Equal canonical terms are equal. If the canonical terms differ, a second
proved pass lifts width changes out of bitwise operators and compares again.
The second pass runs only after the first comparison fails, so every pair
that the first comparison accepts stays accepted. -/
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
