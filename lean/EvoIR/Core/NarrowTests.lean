import EvoIR.Core.SourceTargetCheck

/-! Finite regressions of the narrow integer types at the source level: one group of rows for
each rule of C11 that decides their meaning, well-formedness cases, and the pairs of source and
EvoIR that the checker accepts, with mutations of a correct target that it must refuse. They are
not a universal proof. `char` is unsigned on the target. -/
namespace EvoIR.Core.Source.NarrowTests

/-! ### Values: the rules of C11 6.3 -/

-- 6.3.1.1p2: the integer promotions. Every value of a type below `int` fits in `int`.
example : [IntType.bool, .char, .schar, .uchar, .short, .ushort].all (·.promote == .int) = true := by
  decide
example : [IntType.int, .uint, .long, .ulong, .longLong, .ulongLong].all (fun t => t.promote == t) = true := by
  decide
example : (Value.ofNat .ushort 65535).cast .int = Value.ofNat .int 65535 := by decide
example : (Value.ofInt .schar (-1)).cast .int = Value.ofInt .int (-1) := by decide

-- 6.3.1.1: the rank of `_Bool` is below the three character types, which share one rank, and
-- `char` has the rank and the width of `unsigned char`. It is a type of its own.
example : IntType.bool.rank < IntType.char.rank ∧ IntType.char.rank = IntType.schar.rank ∧
    IntType.schar.rank = IntType.uchar.rank ∧ IntType.uchar.rank < IntType.short.rank ∧
    IntType.short.rank = IntType.ushort.rank ∧ IntType.ushort.rank < IntType.int.rank := by decide
example : IntType.char ≠ IntType.uchar ∧ IntType.char.signed = false ∧ IntType.char.width = 8 := by decide
example : [IntType.bool, .char, .uchar, .ushort].all (!·.signed) = true := by decide
example : [IntType.schar, .short].all (·.signed) = true := by decide

-- 6.3.1.2: a conversion to `_Bool` is `value != 0`, not a truncation.
example : (Value.ofNat .int 256).cast .bool = Value.ofNat .bool 1 := by decide
example : (Value.ofNat .int 256).cast .uchar = Value.ofNat .uchar 0 := by decide
example : (Value.ofNat .ulong 0x100000000).cast .bool = Value.ofNat .bool 1 := by decide
example : (Value.ofInt .int (-1)).cast .bool = Value.ofNat .bool 1 := by decide
example : (Value.ofNat .int 0).cast .bool = Value.ofNat .bool 0 := by decide
example : (Value.ofNat .uchar 0).cast .bool = Value.ofNat .bool 0 := by decide
example : (Value.ofNat .bool 1).cast .bool = Value.ofNat .bool 1 := by decide

-- 6.3.1.3p2: an unsigned destination takes the value modulo 2^N.
example : (Value.ofInt .int (-1)).cast .uchar = Value.ofNat .uchar 255 := by decide
example : (Value.ofNat .int 300).cast .uchar = Value.ofNat .uchar 44 := by decide
example : (Value.ofInt .long (-1)).cast .ushort = Value.ofNat .ushort 65535 := by decide
example : (Value.ofNat .uint 0xffffffff).cast .char = Value.ofNat .char 255 := by decide
-- 6.3.1.3p3: a signed destination wraps modulo 2^N, as GCC 14 defines it.
example : (Value.ofNat .int 128).cast .schar = Value.ofInt .schar (-128) := by decide
example : (Value.ofNat .int 255).cast .schar = Value.ofInt .schar (-1) := by decide
example : (Value.ofNat .int 65535).cast .short = Value.ofInt .short (-1) := by decide
example : (Value.ofNat .uchar 200).cast .schar = Value.ofInt .schar (-56) := by decide
-- 6.3.1.3p1: a value that the destination holds keeps its number.
example : (Value.ofInt .schar (-56)).cast .int = Value.ofInt .int (-56) := by decide
example : (Value.ofInt .schar (-56)).cast .uint = Value.ofNat .uint 0xffffffc8 := by decide
example : (Value.ofNat .uchar 200).cast .long = Value.ofInt .long 200 := by decide
example : (Value.ofNat .bool 1).cast .short = Value.ofInt .short 1 := by decide

-- 6.3.1.8: the usual arithmetic conversions follow the promotions, so no result is narrow and
-- an `unsigned short` meets `unsigned short` as an `int`.
example : usualType .uchar .schar = .int := by decide
example : usualType .ushort .ushort = .int := by decide
example : usualType .bool .bool = .int := by decide
example : usualType .uint .uchar = .uint := by decide
example : usualType .ushort .uint = .uint := by decide
example : usualType .long .short = .long := by decide
example : usualType .ulong .schar = .ulong := by decide
example : usualType .uint .long = .long := by decide
example : ([IntType.bool, .char, .schar, .uchar, .short, .ushort, .int].flatMap fun a =>
    [IntType.bool, .char, .schar, .uchar, .short, .ushort, .int].map fun b => usualType a b).all
    (· == .int) = true := by decide

/-! ### Operators: the rules of C11 6.5 -/

-- 6.5.3.3p1 to p4: `+`, `-` and `~` promote their operand, and the result has the promoted type.
example : unaryValue .neg (.ofNat .uchar 1) = .ok (.ofInt .int (-1)) := by decide
example : unaryValue .neg (.ofInt .schar (-128)) = .ok (.ofInt .int 128) := by decide
example : unaryValue .bitNot (.ofNat .uchar 0) = .ok (.ofInt .int (-1)) := by decide
example : unaryValue .bitNot (.ofNat .bool 1) = .ok (.ofInt .int (-2)) := by decide
example : unaryValue .plus (.ofInt .schar (-3)) = .ok (.ofInt .int (-3)) := by decide
-- 6.5.3.3p5: `!` has type `int`.
example : unaryValue .not (.ofNat .ushort 0) = .ok (.ofNat .int 1) := by decide
example : unaryValue .not (.ofNat .uchar 7) = .ok (.ofNat .int 0) := by decide
-- 6.5.5 and 6.5.6: the operation is in `int`, so nothing wraps in the narrow type.
example : binaryValue .add (.ofNat .uchar 200) (.ofNat .uchar 100) = .ok (.ofNat .int 300) := by decide
example : binaryValue .sub (.ofNat .ushort 0) (.ofNat .ushort 1) = .ok (.ofInt .int (-1)) := by decide
example : binaryValue .mul (.ofInt .schar (-128)) (.ofInt .schar (-128)) = .ok (.ofNat .int 16384) := by decide
example : binaryValue .div (.ofInt .schar (-128)) (.ofInt .schar (-1)) = .ok (.ofNat .int 128) := by decide
example : binaryValue .rem (.ofInt .short (-7)) (.ofNat .uchar 3) = .ok (.ofInt .int (-1)) := by decide
example : binaryValue .div (.ofNat .uchar 1) (.ofNat .bool 0) = .error (.diagnostic 3002) := by decide
-- 6.3.1.8 with a wider operand: the narrow one converts to it.
example : binaryValue .sub (.ofNat .uint 1) (.ofNat .uchar 2) = .ok (.ofNat .uint 0xffffffff) := by decide
example : binaryValue .add (.ofInt .long 5) (.ofInt .schar (-1)) = .ok (.ofInt .long 4) := by decide
example : binaryValue .add (.ofNat .ulong 0) (.ofInt .schar (-1)) = .ok (.ofNat .ulong 0xffffffffffffffff) := by decide
-- 6.5.8 and 6.5.9: both operands convert to `int`, and the result has type `int`.
example : binaryValue .lt (.ofInt .schar (-1)) (.ofNat .uchar 255) = .ok (.ofNat .int 1) := by decide
example : binaryValue .eq (.ofNat .uchar 255) (.ofInt .schar (-1)) = .ok (.ofNat .int 0) := by decide
example : binaryValue .ge (.ofNat .ushort 0) (.ofNat .bool 1) = .ok (.ofNat .int 0) := by decide
-- 6.5.10 to 6.5.12: the bitwise operators work in the converted type.
example : binaryValue .bitAnd (.ofInt .schar (-1)) (.ofNat .uchar 0xf0) = .ok (.ofNat .int 0xf0) := by decide
example : binaryValue .bitXor (.ofInt .schar (-1)) (.ofNat .uchar 0xff) = .ok (.ofInt .int (-256)) := by decide
-- 6.5.13 and 6.5.14: the operands compare against zero.
example : binaryValue .and (.ofNat .uchar 0) (.ofNat .int 1) = .ok (.ofNat .int 0) := by decide
example : binaryValue .or (.ofNat .uchar 0) (.ofInt .schar (-1)) = .ok (.ofNat .int 1) := by decide
-- 6.5.17: a comma expression has the type of its right operand, which has no promotion.
example : binaryValue .comma (.ofNat .int 0) (.ofNat .uchar 255) = .ok (.ofNat .uchar 255) := by decide
-- 6.5.7p3: each operand has its promotion. The result has the type of the promoted left operand,
-- and the count is not masked.
example : binaryValue .shr (.ofNat .uchar 255) (.ofNat .uchar 4) = .ok (.ofNat .int 15) := by decide
example : binaryValue .shr (.ofInt .schar (-128)) (.ofNat .uchar 7) = .ok (.ofInt .int (-1)) := by decide
example : binaryValue .shr (.ofNat .ushort 0xffff) (.ofInt .schar 8) = .ok (.ofNat .int 0xff) := by decide
example : binaryValue .shr (.ofNat .int 1) (.ofNat .uchar 33) = .error (.diagnostic 3005) := by decide
example : binaryValue .shr (.ofNat .int 1) (.ofInt .schar (-1)) = .error (.diagnostic 3005) := by decide
example : binaryValue .shl (.ofNat .uint 1) (.ofNat .uchar 31) = .ok (.ofNat .uint 0x80000000) := by decide
example : binaryValue .shl (.ofNat .uint 1) (.ofNat .uchar 32) = .error (.diagnostic 3005) := by decide
-- A narrow left operand promotes to the signed `int`, and a signed left shift stays outside.
example : binaryValue .shl (.ofNat .uchar 1) (.ofNat .int 1) = .error (.malformed "signed left shift is outside core-v1") := by decide

/-! ### Programs: assignment, `++`, `switch` and the other forms -/

private def q (t : IntType) : QualifiedType := ⟨t, false⟩
private def lit (n : Int) (t : IntType := .int) : Expr := .literal t (BitVec.ofInt t.width n).toNat
private def v (t : IntType) (id : Nat) : Expr := .ident t id
private def cast (t : IntType) (e : Expr) : Expr := .cast t (q t) e
private def set (t : IntType) (id : Nat) (e : Expr) : Expr := .assign t .set id (q t) (v t id) e
private def compound (t : IntType) (op : Assignment) (id : Nat) (e : Expr) : Expr :=
  .assign t op id (q t) (v t id) e
private def upd (t : IntType) (op : Update) (id : Nat) : Expr := .update t op id (q t) (v t id)
private def ret (t : IntType) (e : Expr) : Stmt := .return (q t) e
private def decl (t : IntType) (id : Nat) (e : Expr) : BlockItem :=
  .declaration ⟨id, "v", q t, .none, some (q t, e)⟩
private def stmt (e : Expr) : BlockItem := .statement (.expression e)

/-- `R f(P x)` with `x` the symbol 1. -/
private def fn (p r : IntType) (items : List BlockItem) : Program :=
  ⟨[100], [⟨100, "f", q r, false, [⟨1, q p, .none⟩], .compound items⟩]⟩

private def run (p : Program) (arg : Value) : Option Result :=
  match initial p 100 [arg] with
  | .error fault => some (.error fault)
  | .ok s => match (runSteps p 10000 s).control with
    | .halted r => some r
    | _ => none

private def int (n : Int) : Value := .ofInt .int n
private def ok (t : IntType) (n : Int) : Option Result := some (.ok (.ofInt t n))

/-- `int f(int x) { T v = x; return v; }` -/
private def through (t : IntType) : Program :=
  fn .int .int [decl t 2 (v .int 1), .statement (ret .int (v t 2))]
/-- `int f(int x) { T v = 0; v = x; return v; }` -/
private def assigned (t : IntType) : Program :=
  fn .int .int [decl t 2 (lit 0), stmt (set t 2 (v .int 1)), .statement (ret .int (v t 2))]
/-- `int f(int x) { T v = x; v OP= 3; return v; }` for a compound assignment `OP`. -/
private def compoundWith (t : IntType) (op : Assignment) : Program :=
  fn .int .int [decl t 2 (v .int 1), stmt (compound t op 2 (lit 3)), .statement (ret .int (v t 2))]
/-- `T f(int x) { T v = x; return v++; }` and the other three forms. -/
private def updated (t : IntType) (op : Update) (afterwards : Bool) : Program :=
  fn .int .int [decl t 2 (v .int 1), stmt (upd t op 2),
    .statement (ret .int (if afterwards then v t 2 else upd t .postInc 2))]
/-- `int f(int x) { T v = x; return (int)(v++); }` reads the value of the expression. -/
private def updateValue (t : IntType) (op : Update) : Program :=
  fn .int .int [decl t 2 (v .int 1), .statement (ret .int (upd t op 2))]

/-- `int f(T x) { int y = 0; switch (x) { case C: y = 10; break; case D: y = 20; break; default: y = 7; } return y; }`. -/
private def selects (t : IntType) (c d : Nat) : Program :=
  fn t .int [decl .int 3 (lit 0),
    .statement (.switch (v t 1) [⟨.case .int c, 0⟩, ⟨.case .int d, 2⟩, ⟨.default, 4⟩] [
      stmt (set .int 3 (lit 10)), .statement .break, stmt (set .int 3 (lit 20)), .statement .break,
      stmt (set .int 3 (lit 7))]),
    .statement (ret .int (v .int 3))]

private def runs : List (String × Program × Value × Option Result) := [
  -- 6.5.16.1p2 and 6.3.1.3: an initializer and an assignment convert to the type of the object.
  ("6.3.1.3p2 unsigned char 300 is 44", through .uchar, int 300, ok .int 44),
  ("6.3.1.3p2 plain char is unsigned: 200", through .char, int 200, ok .int 200),
  ("6.3.1.3p3 signed char 200 wraps to -56", through .schar, int 200, ok .int (-56)),
  ("6.3.1.3p3 signed char -129 wraps to 127", through .schar, int (-129), ok .int 127),
  ("6.3.1.3p3 short 40000 wraps to -25536", through .short, int 40000, ok .int (-25536)),
  ("6.3.1.3p2 unsigned short -1 is 65535", through .ushort, int (-1), ok .int 65535),
  ("6.3.1.2 _Bool 256 is 1", through .bool, int 256, ok .int 1),
  ("6.3.1.2 _Bool -1 is 1", through .bool, int (-1), ok .int 1),
  ("6.3.1.2 _Bool 0 is 0", through .bool, int 0, ok .int 0),
  ("6.5.16.1p2 assignment to unsigned char 300 is 44", assigned .uchar, int 300, ok .int 44),
  ("6.5.16.1p2 assignment to signed char 255 is -1", assigned .schar, int 255, ok .int (-1)),
  ("6.5.16.1p2 assignment to _Bool 512 is 1", assigned .bool, int 512, ok .int 1),
  -- 6.5.16.2: `E1 op= E2` computes in the converted type and converts back to the type of `E1`.
  ("6.5.16.2 unsigned char 250 += 3 is 253", compoundWith .uchar .add, int 250, ok .int 253),
  ("6.5.16.2 unsigned char 254 += 3 wraps to 1", compoundWith .uchar .add, int 254, ok .int 1),
  ("6.5.16.2 unsigned char 1 -= 3 wraps to 254", compoundWith .uchar .sub, int 1, ok .int 254),
  ("6.5.16.2 signed char 100 *= 3 wraps to 44", compoundWith .schar .mul, int 100, ok .int 44),
  ("6.5.16.2 signed char -100 *= 3 wraps to -44", compoundWith .schar .mul, int (-100), ok .int (-44)),
  ("6.5.16.2 short 32767 += 3 wraps to -32766", compoundWith .short .add, int 32767, ok .int (-32766)),
  ("6.5.16.2 unsigned char 200 /= 3 is 66", compoundWith .uchar .div, int 200, ok .int 66),
  ("6.5.16.2 signed char -100 %= 3 is -1", compoundWith .schar .rem, int (-100), ok .int (-1)),
  ("6.5.16.2 unsigned char 200 >>= 3 is 25", compoundWith .uchar .shr, int 200, ok .int 25),
  ("6.5.16.2 signed char -100 >>= 3 is -13", compoundWith .schar .shr, int (-100), ok .int (-13)),
  ("6.5.16.2 unsigned char 200 &= 3 is 0", compoundWith .uchar .bitAnd, int 200, ok .int 0),
  ("6.5.16.2 unsigned char 200 |= 3 is 203", compoundWith .uchar .bitOr, int 200, ok .int 203),
  ("6.5.16.2 unsigned char 200 ^= 3 is 203", compoundWith .uchar .bitXor, int 200, ok .int 203),
  ("6.5.16.2 _Bool 0 |= 3 is 1", compoundWith .bool .bitOr, int 0, ok .int 1),
  ("6.5.16.2 _Bool 1 -= 3 is 1", compoundWith .bool .sub, int 1, ok .int 1),
  ("6.5.16.2 _Bool 1 *= 0 is 0", fn .int .int [decl .bool 2 (v .int 1),
    stmt (compound .bool .mul 2 (lit 0)), .statement (ret .int (v .bool 2))], int 1, ok .int 0),
  -- 6.5.2.4 and 6.5.3.1: `++` and `--` add or subtract 1 in the converted type and convert back.
  ("6.5.2.4 unsigned char 255 ++ is 0", updated .uchar .postInc true, int 255, ok .int 0),
  ("6.5.2.4 signed char 127 ++ is -128", updated .schar .postInc true, int 127, ok .int (-128)),
  ("6.5.2.4 short 32767 ++ is -32768", updated .short .preInc true, int 32767, ok .int (-32768)),
  ("6.5.2.4 the value of x++ is the old value", updateValue .uchar .postInc, int 255, ok .int 255),
  ("6.5.3.1 the value of ++x is the new value", updateValue .uchar .preInc, int 255, ok .int 0),
  ("6.5.2.4 the value of x-- is the old value", updateValue .uchar .postDec, int 0, ok .int 0),
  ("6.5.3.1 unsigned char 0 -- is 255", updated .uchar .preDec true, int 0, ok .int 255),
  ("6.5.3.1 the value of --x is the new value", updateValue .uchar .preDec, int 0, ok .int 255),
  ("6.5.3.1 unsigned short 0 -- is 65535", updated .ushort .postDec true, int 0, ok .int 65535),
  ("6.5.3.1 _Bool 0 -- is 1: -1 is not 0", updated .bool .postDec true, int 0, ok .int 1),
  ("6.5.2.4 _Bool 1 ++ is 1: 2 is not 0", updated .bool .postInc true, int 1, ok .int 1),
  ("6.5.2.4 _Bool 0 ++ is 1", updated .bool .postInc true, int 0, ok .int 1),
  -- 6.5.15p5: the arms of `?:` meet in the usual arithmetic conversions.
  ("6.5.15p5 ?: of unsigned char 200 and signed char -1 is an int: 200", fn .int .int [
    .statement (ret .int (.conditional .int (v .int 1) (cast .uchar (lit 200)) (cast .schar (lit (-1)))))],
    int 1, ok .int 200),
  ("6.5.15p5 ?: of unsigned char 200 and signed char -1 is an int: -1", fn .int .int [
    .statement (ret .int (.conditional .int (v .int 1) (cast .uchar (lit 200)) (cast .schar (lit (-1)))))],
    int 0, ok .int (-1)),
  ("6.5.15p5 ?: of unsigned short and unsigned is unsigned", fn .int .uint [
    .statement (ret .uint (.conditional .uint (v .int 1) (cast .ushort (lit 7)) (.literal .uint 1)))],
    int 1, ok .uint 7),
  -- 6.5.17: the value of `(x, e)` keeps the type of `e`.
  ("6.5.17 (x, unsigned char) is an unsigned char", fn .int .uchar [
    .statement (ret .uchar (.comma .uchar (v .int 1) (cast .uchar (lit 255))))], int 0, ok .uchar 255),
  -- 6.8.4.2p5: the selector has its promotion, and a `case` constant converts to the promoted type.
  ("6.8.4.2p5 unsigned char 255 never matches case -1", selects .uchar 0xffffffff 200, .ofNat .uchar 255, ok .int 7),
  ("6.8.4.2p5 unsigned char 200 matches case 200", selects .uchar 0xffffffff 200, .ofNat .uchar 200, ok .int 20),
  ("6.8.4.2p5 unsigned char 44 does not match case 300", selects .uchar 300 200, .ofNat .uchar 44, ok .int 7),
  ("6.8.4.2p5 signed char -1 matches case -1", selects .schar 0xffffffff 255, .ofInt .schar (-1), ok .int 10),
  ("6.8.4.2p5 signed char -1 does not match case 255", selects .schar 0 255, .ofInt .schar (-1), ok .int 7),
  ("6.8.4.2p5 signed char -128 matches case -128", selects .schar 0xffffff80 0, .ofInt .schar (-128), ok .int 10),
  ("6.8.4.2p5 short -1 does not match case 65535", selects .short 65535 0, .ofInt .short (-1), ok .int 7),
  ("6.8.4.2p5 unsigned short 65535 does not match case -1", selects .ushort 0xffffffff 0, .ofNat .ushort 65535, ok .int 7),
  ("6.8.4.2p5 unsigned short 65535 matches case 65535", selects .ushort 0xffffffff 65535, .ofNat .ushort 65535, ok .int 20),
  ("6.8.4.2p5 _Bool 1 matches case 1", selects .bool 1 0, .ofNat .bool 1, ok .int 10),
  ("6.8.4.2p5 _Bool 1 does not match case 257", selects .bool 257 0, .ofNat .bool 1, ok .int 7),
  ("6.8.4.2p5 plain char 200 matches case 200", selects .char 200 0, .ofNat .char 200, ok .int 10)]

/-! ### Well-formedness: the types that the validator derives -/

private def expression (e : Expr) : Program := fn .int .int [
  decl .uchar 2 (cast .uchar (v .int 1)), decl .schar 3 (cast .schar (v .int 1)),
  decl .uint 4 (.literal .uint 1), .statement (.expression e), .statement (ret .int (lit 0))]
private def c8 : Expr := v .uchar 2
private def s8 : Expr := v .schar 3

private def wellFormed : List (String × Program × Bool) := [
  ("6.3.1.8 the sum of two narrow operands is an int", expression (.binary .int .add c8 s8), true),
  ("6.3.1.8 the sum of two narrow operands is not unsigned char", expression (.binary .uchar .add c8 c8), false),
  ("6.3.1.8 the sum of two unsigned chars is not unsigned", expression (.binary .uint .add c8 c8), false),
  ("6.3.1.8 a narrow operand meets an unsigned int in unsigned int", expression (.binary .uint .add c8 (v .uint 4)), true),
  ("6.5.3.3 the negation of a narrow operand is an int", expression (.unary .int .neg c8), true),
  ("6.5.3.3 the negation of an unsigned char is not an unsigned char", expression (.unary .uchar .neg c8), false),
  ("6.5.3.3 the complement of a narrow operand is an int", expression (.unary .int .bitNot s8), true),
  ("6.5.3.3 ! has type int", expression (.unary .int .not c8), true),
  ("6.5.3.3 ! has not the type of its operand", expression (.unary .uchar .not c8), false),
  ("6.5.15p5 ?: of two narrow arms is an int", expression (.conditional .int (v .int 1) c8 s8), true),
  ("6.5.15p5 ?: of two unsigned chars is not an unsigned char", expression (.conditional .uchar (v .int 1) c8 c8), false),
  ("6.5.17 the type of a comma expression is that of its right operand", expression (.comma .uchar (lit 0) c8), true),
  ("6.5.17 the type of a comma expression is not the promoted type", expression (.comma .int (lit 0) c8), false),
  ("6.5.8 a comparison has type int", expression (.binary .int .lt c8 s8), true),
  ("6.5.8 a comparison has not the type of its operands", expression (.binary .uchar .lt c8 c8), false),
  ("6.5.7p3 the result of a shift has the promoted left type: int", expression (.binary .int .shr c8 c8), true),
  ("6.5.7p3 the result of a shift has not the left type: unsigned char", expression (.binary .uchar .shr c8 c8), false),
  ("6.5.7p3 an unsigned left operand may shift by a narrow count", expression (.binary .uint .shl (v .uint 4) c8), true),
  ("6.5.7p3 a narrow left operand promotes to a signed int, so << is outside", expression (.binary .int .shl c8 (lit 1)), false),
  ("6.5.16.2 <<= of a narrow operand is outside", expression (compound .uchar .shl 2 (lit 1)), false),
  ("6.5.16.2 >>= of a narrow operand", expression (compound .uchar .shr 2 (lit 1)), true),
  ("6.5.16.1 an assignment has the type of the left operand", expression (set .uchar 2 (lit 5)), true),
  ("6.5.16.1 an assignment has not the type int", expression (.assign .int .set 2 (q .uchar) c8 (lit 5)), false),
  ("6.5.2.4 an update has the type of the object", expression (upd .uchar .postInc 2), true),
  ("6.5.4 a cast has the type of its destination", expression (cast .schar c8), true),
  ("6.5.4 a cast with another result type", expression (.cast .int (q .schar) c8), false)]

/-- The reader refuses a literal below `int`: a character constant has type `int` (6.4.4.4p10). -/
private def readerCases : List (String × String × Bool) := [
  ("6.4.4.4p10 a character literal of type char", "[\"lit\",\"char\",\"61\"]", false),
  ("6.4.4.4p10 a literal of type unsigned char", "[\"lit\",\"uchar\",\"ff\"]", false),
  ("6.4.4.4p10 a literal of type short", "[\"lit\",\"short\",\"0001\"]", false),
  ("6.4.4.4p10 a literal of type _Bool", "[\"lit\",\"bool\",\"1\"]", false),
  ("6.4.4.4p10 a character constant is an int literal", "[\"lit\",\"int\",\"00000061\"]", true),
  ("6.2.5 a name for plain char", "[\"ident\",\"char\",1]", true),
  ("6.2.5 a name for signed char", "[\"ident\",\"schar\",1]", true),
  ("6.2.5 a name for unsigned char", "[\"ident\",\"uchar\",1]", true),
  ("6.2.5 a name for _Bool", "[\"ident\",\"bool\",1]", true),
  ("6.2.5 a name for unsigned short", "[\"ident\",\"ushort\",1]", true),
  ("6.2.5 no name for an unsigned plain char", "[\"ident\",\"unsigned_char\",1]", false),
  ("6.2.5 no name for a signed plain char", "[\"ident\",\"signed_char\",1]", false)]

/-! ### Pairs: a source function and the EvoIR of the compiler

Each target is the EvoIR that `evocc --emit=evoir` writes for the source function. -/

private def source (body : String) : String :=
  s!"[\"core-v1\",\"aarch64-unknown-linux-gnu\",\"checked\",[0],[[\"function\",0,\"f\",[\"int\",false],false,{body}]]]"
private def oneParameter : String := "[[\"parameter\",1,[\"int\",false],\"none\"]]"
private def twoParameters : String :=
  "[[\"parameter\",1,[\"int\",false],\"none\"],[\"parameter\",2,[\"int\",false],\"none\"]]"

/-- `int f(int x) { unsigned char c = x; return c; }` -/
private def byteSource : String := source (oneParameter ++ r#",["compound",[["object",2,"c",["uchar",false],"none",["store_scalar",["uchar",false],["ident","int",1]]],["return",["int",false],["ident","uchar",2]]]]"#)
private def byteTarget : String := r#"func @f(%arg0: bits<32>) -> (bits<32>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: bits<32>):
    %v1 = trunc.bits<8> %v0
    %v2 = zext.bits<32> %v1
    ret %v2
}"#

/-- `int f(int x) { signed char c = x; return c + 1; }` -/
private def signedSource : String := source (oneParameter ++ r#",["compound",[["object",2,"c",["schar",false],"none",["store_scalar",["schar",false],["ident","int",1]]],["return",["int",false],["binary","int","add",["ident","schar",2],["lit","int","00000001"]]]]]"#)
private def signedTarget : String := r#"func @f(%arg0: bits<32>) -> (bits<32>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=true, may_unwind=false }
{
^entry(%v0: bits<32>):
    %v1 = trunc.bits<8> %v0
    %v2 = const.bits<32> 1
    %v3 = sext.bits<32> %v1
    %v4 = signed_add_defined %v3, %v2
    ub.assume.signed_overflow %v4
    %v5 = add.bits<32> %v3, %v2
    ret %v5
}"#

/-- `int f(int x) { _Bool b = x; return b; }` -/
private def boolSource : String := source (oneParameter ++ r#",["compound",[["object",2,"b",["bool",false],"none",["store_scalar",["bool",false],["ident","int",1]]],["return",["int",false],["ident","bool",2]]]]"#)
private def boolTarget : String := r#"func @f(%arg0: bits<32>) -> (bits<32>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: bits<32>):
    %v1 = const.bits<32> 0
    %v2 = icmp.ne %v0, %v1
    %v3 = zext.bits<32> %v2
    ret %v3
}"#

/-- `int f(int x, int y) { short s = x; short t = y; return s + t; }` -/
private def shortsSource : String := source (twoParameters ++ r#",["compound",[["object",3,"s",["short",false],"none",["store_scalar",["short",false],["ident","int",1]]],["object",4,"t",["short",false],"none",["store_scalar",["short",false],["ident","int",2]]],["return",["int",false],["binary","int","add",["ident","short",3],["ident","short",4]]]]]"#)
private def shortsTarget : String := r#"func @f(%arg0: bits<32>, %arg1: bits<32>) -> (bits<32>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=true, may_unwind=false }
{
^entry(%v0: bits<32>, %v1: bits<32>):
    %v2 = trunc.bits<16> %v0
    %v3 = trunc.bits<16> %v1
    %v4 = sext.bits<32> %v2
    %v5 = sext.bits<32> %v3
    %v6 = signed_add_defined %v4, %v5
    ub.assume.signed_overflow %v6
    %v7 = add.bits<32> %v4, %v5
    ret %v7
}"#

/-- `int f(int x) { unsigned short t = x; return !t; }` -/
private def notSource : String := source (oneParameter ++ r#",["compound",[["object",2,"t",["ushort",false],"none",["store_scalar",["ushort",false],["ident","int",1]]],["return",["int",false],["unary","int","not",["ident","ushort",2]]]]]"#)
private def notTarget : String := r#"func @f(%arg0: bits<32>) -> (bits<32>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: bits<32>):
    %v1 = trunc.bits<16> %v0
    %v2 = const.bits<16> 0
    %v3 = icmp.eq %v1, %v2
    %v4 = zext.bits<32> %v3
    ret %v4
}"#

/-- `int f(int x) { unsigned char c = (x > 5); return c + 1; }` -/
private def compareSource : String := source (oneParameter ++ r#",["compound",[["object",2,"c",["uchar",false],"none",["store_scalar",["uchar",false],["binary","int","gt",["ident","int",1],["lit","int","00000005"]]]],["return",["int",false],["binary","int","add",["ident","uchar",2],["lit","int","00000001"]]]]]"#)
private def compareTarget : String := r#"func @f(%arg0: bits<32>) -> (bits<32>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=true, may_unwind=false }
{
^entry(%v0: bits<32>):
    %v1 = const.bits<32> 5
    %v2 = icmp.slt %v1, %v0
    %v3 = zext.bits<8> %v2
    %v4 = const.bits<32> 1
    %v5 = zext.bits<32> %v3
    %v6 = signed_add_defined %v5, %v4
    ub.assume.signed_overflow %v6
    %v7 = add.bits<32> %v5, %v4
    ret %v7
}"#

/-- `int f(int x) { _Bool b = x > 3; if (b) return 1; return 2; }` -/
private def conditionSource : String := source (oneParameter ++ r#",["compound",[["object",2,"b",["bool",false],"none",["store_scalar",["bool",false],["binary","int","gt",["ident","int",1],["lit","int","00000003"]]]],["if",["ident","bool",2],["return",["int",false],["lit","int","00000001"]],null],["return",["int",false],["lit","int","00000002"]]]]"#)
private def conditionTarget : String := r#"func @f(%arg0: bits<32>) -> (bits<32>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: bits<32>):
    %v1 = const.bits<32> 3
    %v2 = icmp.slt %v1, %v0
    cond_br %v2, ^b1(), ^b2()

^b1():
    %v3 = const.bits<32> 1
    ret %v3

^b2():
    %v4 = const.bits<32> 2
    ret %v4
}"#

/-- `int f(int x, int y) { unsigned char c = y & 7; return x >> c; }` -/
private def countSource : String := source (twoParameters ++ r#",["compound",[["object",3,"c",["uchar",false],"none",["store_scalar",["uchar",false],["binary","int","bit_and",["ident","int",2],["lit","int","00000007"]]]],["return",["int",false],["binary","int","shr",["ident","int",1],["ident","uchar",3]]]]]"#)
private def countTarget : String := r#"func @f(%arg0: bits<32>, %arg1: bits<32>) -> (bits<32>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=true, may_unwind=false }
{
^entry(%v0: bits<32>, %v1: bits<32>):
    %v2 = const.bits<32> 7
    %v3 = and.bits<32> %v1, %v2
    %v4 = trunc.bits<8> %v3
    %v5 = zext.bits<32> %v4
    %v6 = shift_count_defined.signed %v0, %v5
    ub.assume.invalid_shift_count %v6
    %v7 = ashr.bits<32> %v0, %v5
    ret %v7
}"#

/-- `int f(int x) { unsigned char c = x; c += 200; return c; }` -/
private def updateSource : String := source (oneParameter ++ r#",["compound",[["object",2,"c",["uchar",false],"none",["store_scalar",["uchar",false],["ident","int",1]]],["expr",["assign","uchar","add",2,["uchar",false],["ident","uchar",2],["lit","int","000000c8"]]],["return",["int",false],["ident","uchar",2]]]]"#)
private def updateTarget : String := r#"func @f(%arg0: bits<32>) -> (bits<32>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=true, may_unwind=false }
{
^entry(%v0: bits<32>):
    %v1 = trunc.bits<8> %v0
    %v2 = const.bits<32> 200
    %v3 = zext.bits<32> %v1
    %v4 = signed_add_defined %v3, %v2
    ub.assume.signed_overflow %v4
    %v5 = add.bits<32> %v3, %v2
    %v6 = trunc.bits<8> %v5
    %v7 = zext.bits<32> %v6
    ret %v7
}"#

/-- `int f(int x) { unsigned char a = x; signed char b = x >> 8; return a < b; }` -/
private def mixedSource : String := source (oneParameter ++ r#",["compound",[["object",2,"a",["uchar",false],"none",["store_scalar",["uchar",false],["ident","int",1]]],["object",3,"b",["schar",false],"none",["store_scalar",["schar",false],["binary","int","shr",["ident","int",1],["lit","int","00000008"]]]],["return",["int",false],["binary","int","lt",["ident","uchar",2],["ident","schar",3]]]]]"#)
private def mixedTarget : String := r#"func @f(%arg0: bits<32>) -> (bits<32>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=true, may_unwind=false }
{
^entry(%v0: bits<32>):
    %v1 = trunc.bits<8> %v0
    %v2 = const.bits<32> 8
    %v3 = shift_count_defined.signed %v0, %v2
    ub.assume.invalid_shift_count %v3
    %v4 = ashr.bits<32> %v0, %v2
    %v5 = trunc.bits<8> %v4
    %v6 = zext.bits<32> %v1
    %v7 = sext.bits<32> %v5
    %v8 = icmp.slt %v6, %v7
    %v9 = zext.bits<32> %v8
    ret %v9
}"#

/-- `int f(int x) { unsigned char c = x; int y = 0; switch (c) { case 1: y = 10; break;
case 200: y = 20; break; case 300: y = 30; break; default: y = 7; } return y; }` -/
private def unsignedSwitchSource : String := source (oneParameter ++ r#",["compound",[["object",2,"c",["uchar",false],"none",["store_scalar",["uchar",false],["ident","int",1]]],["object",3,"y",["int",false],"none",["store_scalar",["int",false],["lit","int","00000000"]]],["switch",["ident","uchar",2],[["case","int","00000001"],["expr",["assign","int","set",3,["int",false],["ident","int",3],["lit","int","0000000a"]]],["break"],["case","int","000000c8"],["expr",["assign","int","set",3,["int",false],["ident","int",3],["lit","int","00000014"]]],["break"],["case","int","0000012c"],["expr",["assign","int","set",3,["int",false],["ident","int",3],["lit","int","0000001e"]]],["break"],["default"],["expr",["assign","int","set",3,["int",false],["ident","int",3],["lit","int","00000007"]]]]],["return",["int",false],["ident","int",3]]]]"#)
private def unsignedSwitchTarget : String := r#"func @f(%arg0: bits<32>) -> (bits<32>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: bits<32>):
    %v1 = trunc.bits<8> %v0
    %v2 = const.bits<32> 0
    %v3 = zext.bits<32> %v1
    %v4 = const.bits<32> 1
    %v5 = icmp.eq %v3, %v4
    cond_br %v5, ^b1(%v2), ^b2(%v1, %v2, %v3)

^b1(%v6: bits<32>):
    %v7 = const.bits<32> 10
    br ^b7(%v7)

^b2(%v8: bits<8>, %v9: bits<32>, %v10: bits<32>):
    %v11 = const.bits<32> 200
    %v12 = icmp.eq %v10, %v11
    cond_br %v12, ^b3(%v9), ^b4(%v8, %v9, %v10)

^b3(%v13: bits<32>):
    %v14 = const.bits<32> 20
    br ^b7(%v14)

^b4(%v15: bits<8>, %v16: bits<32>, %v17: bits<32>):
    %v18 = const.bits<32> 300
    %v19 = icmp.eq %v17, %v18
    cond_br %v19, ^b5(%v16), ^b6(%v16)

^b5(%v20: bits<32>):
    %v21 = const.bits<32> 30
    br ^b7(%v21)

^b6(%v22: bits<32>):
    %v23 = const.bits<32> 7
    br ^b7(%v23)

^b7(%v24: bits<32>):
    ret %v24
}"#

/-- `int f(int x) { signed char c = x; int y = 0; switch (c) { case -1: y = 10; break;
case 255: y = 20; break; default: y = 7; } return y; }` -/
private def signedSwitchSource : String := source (oneParameter ++ r#",["compound",[["object",2,"c",["schar",false],"none",["store_scalar",["schar",false],["ident","int",1]]],["object",3,"y",["int",false],"none",["store_scalar",["int",false],["lit","int","00000000"]]],["switch",["ident","schar",2],[["case","int","ffffffff"],["expr",["assign","int","set",3,["int",false],["ident","int",3],["lit","int","0000000a"]]],["break"],["case","int","000000ff"],["expr",["assign","int","set",3,["int",false],["ident","int",3],["lit","int","00000014"]]],["break"],["default"],["expr",["assign","int","set",3,["int",false],["ident","int",3],["lit","int","00000007"]]]]],["return",["int",false],["ident","int",3]]]]"#)
private def signedSwitchTarget : String := r#"func @f(%arg0: bits<32>) -> (bits<32>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: bits<32>):
    %v1 = trunc.bits<8> %v0
    %v2 = const.bits<32> 0
    %v3 = sext.bits<32> %v1
    %v4 = const.bits<32> 4294967295
    %v5 = icmp.eq %v3, %v4
    cond_br %v5, ^b1(%v2), ^b2(%v1, %v2, %v3)

^b1(%v6: bits<32>):
    %v7 = const.bits<32> 10
    br ^b5(%v7)

^b2(%v8: bits<8>, %v9: bits<32>, %v10: bits<32>):
    %v11 = const.bits<32> 255
    %v12 = icmp.eq %v10, %v11
    cond_br %v12, ^b3(%v9), ^b4(%v9)

^b3(%v13: bits<32>):
    %v14 = const.bits<32> 20
    br ^b5(%v14)

^b4(%v15: bits<32>):
    %v16 = const.bits<32> 7
    br ^b5(%v16)

^b5(%v17: bits<32>):
    ret %v17
}"#

/-- `unsigned f(unsigned p) { _Bool n = (p & 127); _Bool m = (p & 1) && n; return p + m; }`. The source
spells the false side of `&&` as `(_Bool)0`, which is `0 != 0`, and EvoIR has the constant `0`. -/
private def conjunctionSource : String :=
  "[\"core-v1\",\"aarch64-unknown-linux-gnu\",\"checked\",[0],[[\"function\",0,\"f\",[\"uint\",false],false,[[\"parameter\",1,[\"uint\",false],\"none\"]]" ++
  r#",["compound",[["object",2,"n",["bool",false],"none",["store_scalar",["bool",false],["binary","uint","bit_and",["ident","uint",1],["lit","int","0000007f"]]]],["object",3,"m",["bool",false],"none",["store_scalar",["bool",false],["binary","int","and",["binary","uint","bit_and",["ident","uint",1],["lit","int","00000001"]],["ident","bool",2]]]],["return",["uint",false],["binary","uint","add",["ident","uint",1],["ident","bool",3]]]]]]]]"#
private def conjunctionTarget : String := r#"func @f(%arg0: bits<32>) -> (bits<32>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: bits<32>):
    %v1 = const.bits<32> 127
    %v2 = and.bits<32> %v0, %v1
    %v3 = const.bits<32> 0
    %v4 = icmp.ne %v2, %v3
    %v5 = const.bits<32> 1
    %v6 = and.bits<32> %v0, %v5
    %v7 = const.bits<32> 0
    %v8 = icmp.ne %v6, %v7
    cond_br %v8, ^b1(%v0, %v4), ^b2(%v0, %v4)

^b1(%v9: bits<32>, %v10: bits<1>):
    br ^b3(%v9, %v10, %v10)

^b2(%v11: bits<32>, %v12: bits<1>):
    %v13 = const.bits<1> 0
    br ^b3(%v11, %v12, %v13)

^b3(%v14: bits<32>, %v15: bits<1>, %v16: bits<1>):
    %v17 = zext.bits<32> %v16
    %v18 = add.bits<32> %v14, %v17
    ret %v18
}"#

/-- `unsigned f(unsigned p, unsigned q) { signed char a = (p < p); unsigned short n = (unsigned short)((a < q) ? a : q);
return n; }`. The source converts the comparison to `signed char`, the arm to `unsigned`, and the result to
`unsigned short`: `trunc 16 (sext 32 (trunc 8 (zext 32 b)))`, while EvoIR has `trunc 16 (sext 32 (zext 8 b))`. -/
private def arms2Source : String :=
  "[\"core-v1\",\"aarch64-unknown-linux-gnu\",\"checked\",[0],[[\"function\",0,\"f\",[\"uint\",false],false,[[\"parameter\",1,[\"uint\",false],\"none\"],[\"parameter\",2,[\"uint\",false],\"none\"]]" ++
  r#",["compound",[["object",3,"a",["schar",false],"none",["store_scalar",["schar",false],["binary","int","lt",["ident","uint",1],["ident","uint",1]]]],["object",4,"n",["ushort",false],"none",["store_scalar",["ushort",false],["cast","ushort",["ushort",false],["conditional","uint",["binary","int","lt",["ident","schar",3],["ident","uint",2]],["ident","schar",3],["ident","uint",2]]]]],["return",["uint",false],["ident","ushort",4]]]]]]]"#
private def arms2Target : String := r#"func @f(%arg0: bits<32>, %arg1: bits<32>) -> (bits<32>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: bits<32>, %v1: bits<32>):
    %v2 = icmp.ult %v0, %v0
    %v3 = zext.bits<8> %v2
    %v4 = sext.bits<32> %v3
    %v5 = icmp.ult %v4, %v1
    cond_br %v5, ^b1(%v0, %v1, %v3), ^b2(%v0, %v1, %v3)

^b1(%v6: bits<32>, %v7: bits<32>, %v8: bits<8>):
    %v9 = sext.bits<32> %v8
    br ^b3(%v6, %v7, %v8, %v9)

^b2(%v10: bits<32>, %v11: bits<32>, %v12: bits<8>):
    br ^b3(%v10, %v11, %v12, %v11)

^b3(%v13: bits<32>, %v14: bits<32>, %v15: bits<8>, %v16: bits<32>):
    %v17 = trunc.bits<16> %v16
    %v18 = zext.bits<32> %v17
    ret %v18
}"#

/-- `int f(unsigned p) { signed char a = p; unsigned short n = a; return !n; }`. The source promotes `n` and
tests it at 32 bits, `cmp eq (zext 32 (sext 16 b)) 0`. EvoIR tests it at 16 bits, `cmp eq (sext 16 b) 0`,
and the compare of the sign extension lifts once more to the byte. -/
private def signZeroSource : String :=
  r#"["core-v1","aarch64-unknown-linux-gnu","checked",[0],[["function",0,"f",["int",false],false,[["parameter",1,["uint",false],"none"]],["compound",[["object",2,"acc",["schar",false],"none",["store_scalar",["schar",false],["ident","uint",1]]],["object",3,"n6",["ushort",false],"none",["store_scalar",["ushort",false],["ident","schar",2]]],["return",["int",false],["unary","int","not",["ident","ushort",3]]]]]]]]"#
private def signZeroTarget : String := r#"func @f(%arg0: bits<32>) -> (bits<32>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: bits<32>):
    %v1 = trunc.bits<8> %v0
    %v2 = sext.bits<16> %v1
    %v3 = const.bits<16> 0
    %v4 = icmp.eq %v2, %v3
    %v5 = zext.bits<32> %v4
    ret %v5
}"#

private def pairs : List (String × String × String) := [
  ("an unsigned char local is the zero extension of the low byte", byteSource, byteTarget),
  ("a signed char local is the sign extension of the low byte", signedSource, signedTarget),
  ("6.3.1.2 a conversion to _Bool tests against zero", boolSource, boolTarget),
  ("6.3.1.1p2 two shorts add as ints", shortsSource, shortsTarget),
  ("6.5.3.3p5 ! of an unsigned short tests the promoted value", notSource, notTarget),
  ("6.5.8 a comparison converts to unsigned char by a zero extension", compareSource, compareTarget),
  ("6.3.1.2 a _Bool made by a comparison is a condition", conditionSource, conditionTarget),
  ("6.5.7p3 the count of a shift may be an unsigned char", countSource, countTarget),
  ("6.5.16.2 a compound assignment converts back to unsigned char", updateSource, updateTarget),
  ("6.3.1.8 an unsigned char and a signed char compare as ints", mixedSource, mixedTarget),
  ("6.5.3.3p5 ! of an unsigned short made from a signed char tests the sign extension", signZeroSource, signZeroTarget),
  ("6.5.13 the false side of && is the constant of a _Bool", conjunctionSource, conjunctionTarget),
  ("6.5.15p5 the arms of ?: meet in unsigned, and the result converts to unsigned short", arms2Source, arms2Target),
  ("6.8.4.2p5 an unsigned char selector is promoted before the labels", unsignedSwitchSource, unsignedSwitchTarget),
  ("6.8.4.2p5 a signed char selector is promoted before the labels", signedSwitchSource, signedSwitchTarget)]

private def replaceOnce (text old new : String) : String :=
  match text.splitOn old with
  | [before, after] => before ++ new ++ after
  | _ => text

/-- A mutation of `base` that must change the text, or it would test nothing. -/
private def mutate (name source base old new : String) : String × String × String × Bool :=
  (name, source, replaceOnce base old new, (base.splitOn old).length == 2)

private def mutants : List (String × String × String × Bool) := [
  -- The wrong narrow type: a sign extension of an unsigned value, a zero extension of a signed
  -- value, and a width that is not the width of the type.
  mutate "a sign extension of an unsigned char" byteSource byteTarget
    "%v2 = zext.bits<32> %v1" "%v2 = sext.bits<32> %v1",
  mutate "a zero extension of a signed char" signedSource signedTarget
    "%v3 = sext.bits<32> %v1" "%v3 = zext.bits<32> %v1",
  mutate "a zero extension of a short" shortsSource shortsTarget
    "%v4 = sext.bits<32> %v2" "%v4 = zext.bits<32> %v2",
  mutate "a signed char that is a short" signedSource signedTarget
    "%v1 = trunc.bits<8> %v0" "%v1 = trunc.bits<16> %v0",
  mutate "an unsigned short that is an unsigned char" notSource notTarget
    "%v1 = trunc.bits<16> %v0\n    %v2 = const.bits<16> 0" "%v1 = trunc.bits<8> %v0\n    %v2 = const.bits<8> 0",
  -- The narrowing is dropped.
  mutate "a target that drops the truncation" byteSource byteTarget
    "%v1 = trunc.bits<8> %v0\n    %v2 = zext.bits<32> %v1\n    ret %v2" "ret %v0",
  mutate "a target that drops the truncation after a compound assignment" updateSource updateTarget
    "    %v6 = trunc.bits<8> %v5\n    %v7 = zext.bits<32> %v6\n    ret %v7" "    ret %v5",
  (let dropped := (replaceOnce shortsTarget "    %v4 = sext.bits<32> %v2\n" "").replace "%v4" "%v0"
   ("a target that uses the int in place of the sign extension of a short", shortsSource, dropped,
     dropped != shortsTarget)),
  -- 6.3.1.2: `_Bool` is `value != 0`.
  mutate "a conversion to _Bool by truncation" boolSource boolTarget
    "%v1 = const.bits<32> 0\n    %v2 = icmp.ne %v0, %v1" "%v2 = trunc.bits<1> %v0",
  -- A comparison is 0 or 1: its widening is a zero extension.
  mutate "a comparison widened by a sign extension" compareSource compareTarget
    "%v3 = zext.bits<8> %v2" "%v3 = sext.bits<8> %v2",
  -- 6.3.1.8: the compare of an unsigned char and a signed char is a signed compare of ints.
  mutate "an unsigned compare of promoted operands" mixedSource mixedTarget
    "%v8 = icmp.slt %v6, %v7" "%v8 = icmp.ult %v6, %v7",
  mutate "a zero extension of the signed operand of a compare" mixedSource mixedTarget
    "%v7 = sext.bits<32> %v5" "%v7 = zext.bits<32> %v5",
  -- 6.8.4.2p5: the labels see the promoted selector. A compare of the narrow selector with the
  -- truncated constant matches 44 for `case 300`, and -1 for `case 255`.
  mutate "a switch that compares a narrow selector without its promotion (case 300)"
    unsignedSwitchSource unsignedSwitchTarget
    "%v18 = const.bits<32> 300\n    %v19 = icmp.eq %v17, %v18" "%v18 = const.bits<8> 44\n    %v19 = icmp.eq %v15, %v18",
  mutate "a switch that compares a narrow selector without its promotion (case 255)"
    signedSwitchSource signedSwitchTarget
    "%v11 = const.bits<32> 255\n    %v12 = icmp.eq %v10, %v11" "%v11 = const.bits<8> 255\n    %v12 = icmp.eq %v8, %v11",
  mutate "a switch whose selector is zero extended in place of sign extended" signedSwitchSource signedSwitchTarget
    "%v3 = sext.bits<32> %v1" "%v3 = zext.bits<32> %v1",
  -- 6.5.3.3p5: `!` is 1 when the operand is 0.
  mutate "a ! that tests for a nonzero value" signZeroSource signZeroTarget
    "%v4 = icmp.eq %v2, %v3" "%v4 = icmp.ne %v2, %v3",
  -- 6.5.13: the result of `&&` is 0 when the left operand is 0.
  mutate "a && whose false side is the constant 1" conjunctionSource conjunctionTarget
    "%v13 = const.bits<1> 0" "%v13 = const.bits<1> 1",
  mutate "a && with the arms of the branch swapped" conjunctionSource conjunctionTarget
    "cond_br %v8, ^b1(%v0, %v4), ^b2(%v0, %v4)" "cond_br %v8, ^b2(%v0, %v4), ^b1(%v0, %v4)",
  -- 6.3.1.3p2: the result converts to unsigned short, not to unsigned char.
  mutate "a conditional whose result is cut to eight bits" arms2Source arms2Target
    "%v17 = trunc.bits<16> %v16" "%v17 = trunc.bits<8> %v16",
  -- A guard on the count of a shift: the count is the byte, extended without a sign.
  mutate "a shift whose count is a sign extension of the byte" countSource countTarget
    "%v5 = zext.bits<32> %v4" "%v5 = sext.bits<32> %v4"]

/-- 0: a text does not read, 1: the checker refuses the pair, 2: the checker accepts it. -/
private def status (source target : String) : Nat :=
  match readProgram source, IR.Reader.readProgram target with
  | .ok s, .ok t => if (Symbolic.checkSourceTargetPair s t .finite).isSome then 2 else 1
  | _, _ => 0

def narrowSelfTest : IO UInt32 := do
  let mut failures := 0
  for (name, p, arg, expected) in runs do
    if (checkWellFormed p).toOption.isNone then
      IO.eprintln s!"narrow fixture refused by the validator: {name}"
      failures := failures + 1
    if run p arg != expected then
      IO.eprintln s!"narrow run mismatch: {name}: {reprStr (run p arg)}"
      failures := failures + 1
  for (name, p, expected) in wellFormed do
    if (checkWellFormed p).toOption.isSome != expected then
      IO.eprintln s!"narrow well-formedness mismatch: {name}"
      failures := failures + 1
  for (name, text, expected) in readerCases do
    let parsed := (Lean.Json.parse text).toOption.bind (parseExpr 1024)
    if parsed.isSome != expected then
      IO.eprintln s!"narrow reader mismatch: {name}"
      failures := failures + 1
  -- The correct targets are accepted: a check of mutants means nothing otherwise.
  for (name, source, target) in pairs do
    if status source target != 2 then
      IO.eprintln s!"narrow target refused: the correct EvoIR is not accepted: {name}"
      failures := failures + 1
  for (name, source, target, changed) in mutants do
    if !changed then
      IO.eprintln s!"narrow mutation did not change the target: {name}"
      failures := failures + 1
    match status source target with
    | 1 => pure ()
    | 0 =>
      IO.eprintln s!"narrow mutant does not read: {name}"
      failures := failures + 1
    | _ =>
      IO.eprintln s!"narrow mutant accepted: {name}"
      failures := failures + 1
  if failures == 0 then
    IO.println s!"{runs.length} narrow runs, {wellFormed.length} validator cases, {readerCases.length} reader cases, {pairs.length} accepted pairs and {mutants.length} refused mutants pass (no compilation claim)"
    return 0
  return 1

end EvoIR.Core.Source.NarrowTests
