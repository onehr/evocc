import EvoIR.Core.Scalar

/-! Connect the typed source machine's arithmetic to the existing primitive
lowering lemmas. These are still not a whole-function result checker. -/
namespace EvoIR.Core.Source

/-- The source validator's scalar execution contract: a correctly typed value
or one of the admitted checked diagnostics, never a malformed-machine result.
This does not by itself establish local-store or continuation invariants. -/
def ResultSafe (type : IntType) : Result → Prop
  | .ok value => value.type = type
  | .error (.diagnostic code) => code ∈ [3002, 3003, 3004, 3005]
  | .error (.malformed _) => False

theorem arithmetic_result_safe (type : IntType) (value : Int) (constant : Bool) :
    ResultSafe type (arithmeticResult type value constant) := by
  simp only [arithmeticResult]
  split <;> simp [ResultSafe, Value.ofInt]

theorem unary_result_safe (op : Unary) (value : Value) (constant : Bool) :
    ResultSafe (if op == .not then .int else value.type.promote) (unaryValue op value constant) := by
  cases op with
  | neg =>
    have safe := arithmetic_result_safe (value.cast value.type.promote).type
      (-(value.cast value.type.promote).number) constant
    simpa only [Value.cast_type, unaryValue, unaryOfPromoted, beq_iff_eq, reduceCtorEq, if_false,
      Bool.false_eq_true] using safe
  | plus => simp [unaryValue, unaryOfPromoted, ResultSafe]
  | bitNot => simp [unaryValue, unaryOfPromoted, ResultSafe]
  | not => simp [unaryValue, unaryOfPromoted, ResultSafe, Value.boolean, Value.ofNat]

theorem binary_result_safe (op : Binary) (left right : Value) (constant : Bool)
    (admitted : !(op == .shl && left.type.promote.signed) = true) :
    ResultSafe (binaryType op left.type right.type) (binaryValue op left right constant) := by
  cases op with
  | add => exact arithmetic_result_safe _ _ constant
  | sub => exact arithmetic_result_safe _ _ constant
  | mul => exact arithmetic_result_safe _ _ constant
  | div | rem =>
    by_cases zero : (right.cast (usualType left.type right.type)).number = 0
    all_goals by_cases overflow :
      ((usualType left.type right.type).signed = true ∧
        (left.cast (usualType left.type right.type)).number = signedMin (usualType left.type right.type).width) ∧
        (right.cast (usualType left.type right.type)).number = -1
    all_goals simp [binaryType, binaryValue, zero, overflow, ResultSafe, Value.ofInt,
      bind, Except.bind, pure, Except.pure, throw, throwThe, MonadExceptOf.throw]
  | shl | shr =>
    by_cases negative : right.number < 0
    all_goals by_cases high : (left.type.promote.width : Int) ≤ right.number
    all_goals cases signed : left.type.promote.signed
    all_goals simp [binaryType, binaryValue, shiftValue, ResultSafe, negative, high, signed,
      bind, Except.bind, pure, Except.pure, throw, throwThe, MonadExceptOf.throw]
    all_goals simp_all
  | _ => simp [binaryType, binaryValue, ResultSafe, Value.boolean, Value.ofNat,
      pure, Except.pure]

/-- `usualType` of a type with itself is its promotion. -/
theorem usualType_self (t : IntType) : usualType t t = t.promote := by
  cases t <;> rfl

/-- The usual arithmetic conversions give a type that needs no promotion. -/
theorem usualType_promoted (a b : IntType) : (usualType a b).promote = usualType a b := by
  cases a <;> cases b <;> decide

theorem usualType_self_promoted (t : IntType) (promoted : t.promote = t) : usualType t t = t := by
  rw [usualType_self, promoted]

theorem value_ofInt_number (v : Value) : BitVec.ofInt v.type.width v.number = v.bits := by
  cases v with
  | mk type bits =>
    cases type <;> simp [Value.number, IntType.signed]

/-- A value converts to its own type unchanged, a `_Bool` included. -/
theorem value_cast_self (v : Value) : v.cast v.type = v := by
  cases v with
  | mk t bits =>
    unfold Value.cast
    split
    · rename_i h
      subst h
      have bound : bits.toNat < 2 := by simpa [IntType.width] using bits.isLt
      have alternatives : bits = 0#1 ∨ bits = 1#1 := by
        have : bits.toNat = 0 ∨ bits.toNat = 1 := by omega
        rcases this with h | h
        · exact .inl (BitVec.eq_of_toNat_eq h)
        · exact .inr (BitVec.eq_of_toNat_eq h)
      rcases alternatives with rfl | rfl <;> rfl
    · exact congrArg (Value.mk t) (value_ofInt_number ⟨t, bits⟩)

theorem IntType.promote_promote (t : IntType) : t.promote.promote = t.promote := by
  cases t <;> rfl

theorem cast_cast (t : IntType) (v : Value) : (v.cast t).cast t = v.cast t := by
  simpa only [Value.cast_type] using value_cast_self (v.cast t)

/-- The integer promotion keeps the number of a value: all values of a narrow type fit in
`int` (C11 6.3.1.1p2). -/
theorem promote_number (v : Value) : (v.cast v.type.promote).number = v.number := by
  cases v with
  | mk type bits =>
    cases type
    case int | uint | long | ulong | longLong | ulongLong =>
      exact congrArg Value.number (value_cast_self ⟨_, bits⟩)
    all_goals
      have unsignedBound := bits.isLt
      have signedUpper := BitVec.toInt_lt (x := bits)
      have signedLower := BitVec.le_toInt bits
      simp only [IntType.width] at unsignedBound signedUpper signedLower
      simp only [IntType.promote, Value.cast, Value.number, IntType.signed, IntType.width,
        reduceCtorEq, Bool.false_eq_true, ↓reduceIte]
      apply BitVec.toInt_ofInt_eq_self (by decide) <;> omega

def liftChecked (t : IntType) (result : CheckedValue t.width) : Result :=
  match result with
  | .ok bits => .ok ⟨t, bits⟩
  | .error code => .error (.diagnostic code)

def arithmeticSourceOp : SignedArithmetic → Binary
  | .add => .add | .sub => .sub | .mul => .mul

theorem typed_checked_arithmetic (op : SignedArithmetic) (t : IntType)
    (promoted : t.promote = t) (signed : t.signed = true) (x y : BitVec t.width) :
    binaryValue (arithmeticSourceOp op) ⟨t, x⟩ ⟨t, y⟩ =
      liftChecked t (sourceArithmetic op x y) := by
  cases t <;> simp_all [IntType.signed, IntType.promote]
  all_goals cases op <;>
    simp [arithmeticSourceOp, binaryValue, usualType, IntType.signed, IntType.rank,
      IntType.promote, Value.cast, Value.number, arithmeticResult, sourceArithmetic,
      SignedArithmetic.math, liftChecked, Value.ofInt]
  all_goals split <;> simp_all

theorem typed_arithmetic_lowering (op : SignedArithmetic) (t : IntType)
    (promoted : t.promote = t) (signed : t.signed = true) (x y : BitVec t.width) :
    liftChecked t (irArithmetic op x y) =
      binaryValue (arithmeticSourceOp op) ⟨t, x⟩ ⟨t, y⟩ := by
  rw [checked_arithmetic_lowering, typed_checked_arithmetic op t promoted signed]

end EvoIR.Core.Source
