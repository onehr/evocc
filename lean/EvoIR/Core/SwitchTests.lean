import EvoIR.Core.SourceTargetCheck

/-! Finite regressions of the `switch` statement (C11 6.8.4.2): one table of source runs for
each clause of the rule, well-formedness cases, symbolic diagrams, and the mutations of a
correct target that the checker must refuse. They are not a universal proof. -/
namespace EvoIR.Core.Source.SwitchTests

-- The promotion of the controlling expression is the identity on the types from `int` up. A
-- type below `int` promotes to `int` (`NarrowTests`), and the dispatch converts the selector with it.
example : [IntType.int, .uint, .long, .ulong, .longLong, .ulongLong].all
    (fun t => t.promote == t) = true := by decide

/-- A `case` constant converts to the type of the selector, and a label that is not a `case`
never matches by value. -/
example : (Label.case .int 0xffffffff).matches (Value.ofNat .uint 0xffffffff) = true := by decide
example : (Label.case .int 0xffffffff).matches (Value.ofNat .ulong 0xffffffff) = false := by decide
example : (Label.case .int 0xffffffff).matches (Value.ofInt .long (-1)) = true := by decide
example : (Label.case .ulong 0x100000001).matches (Value.ofNat .int 1) = true := by decide
example : Label.default.matches (Value.ofNat .int 0) = false := by decide

/-- The first matching `case` wins, then `default` wherever it stands, then the end of the body. -/
private def labels : List SwitchLabel :=
  [⟨.default, 0⟩, ⟨.case .int 1, 1⟩, ⟨.case .int 2, 1⟩, ⟨.case .int 1, 3⟩]
example : switchStart labels (Value.ofNat .int 1) 4 = 1 := by decide
example : switchStart labels (Value.ofNat .int 2) 4 = 1 := by decide
example : switchStart labels (Value.ofNat .int 3) 4 = 0 := by decide
example : switchStart (labels.drop 1) (Value.ofNat .int 3) 4 = 4 := by decide
example : switchStart [] (Value.ofNat .int 3) 0 = 0 := by decide

private def hex (digits n : Nat) : String :=
  let d := Nat.toDigits 16 n
  String.mk (List.replicate (digits - d.length) '0' ++ d)
private def digitsOf (t : String) : Nat := if t == "int" || t == "uint" then 8 else 16
private def lit (t : String) (n : Nat) : String := s!"[\"lit\",\"{t}\",\"{hex (digitsOf t) n}\"]"
private def q (t : String) : String := s!"[\"{t}\",false]"
private def ident (t : String) (id : Nat) : String := s!"[\"ident\",\"{t}\",{id}]"
private def assign (t : String) (id : Nat) (value : String) : String :=
  s!"[\"expr\",[\"assign\",\"{t}\",\"set\",{id},{q t},{ident t id},{value}]]"
private def binary (t op a b : String) : String := s!"[\"binary\",\"{t}\",\"{op}\",{a},{b}]"
private def ret (t value : String) : String := s!"[\"return\",{q t},{value}]"
private def decl (t : String) (id : Nat) (n : Nat) : String :=
  s!"[\"object\",{id},\"v{id}\",{q t},\"none\",[\"store_scalar\",{q t},{lit t n}]]"
private def compound (items : List String) : String := s!"[\"compound\",[{",".intercalate items}]]"
private def switchOf (selector : String) (items : List String) : String :=
  s!"[\"switch\",{selector},[{",".intercalate items}]]"
private def caseOf (t : String) (n : Nat) : String := s!"[\"case\",\"{t}\",\"{hex (digitsOf t) n}\"]"
private def defaultLabel : String := "[\"default\"]"
private def breakStmt : String := "[\"break\"]"
private def program (t : String) (body : String) : String :=
  s!"[\"core-v1\",\"aarch64-unknown-linux-gnu\",\"checked\",[0],[[\"function\",0,\"f\",{q t},false,[[\"parameter\",1,{q t},\"none\"]],{body}]]]"

/-- `T f(T x) { T y = 0; switch (x) { ITEMS } return y; }` with `int` locals. -/
private def intSwitch (items : List String) : String :=
  program "int" (compound [decl "int" 2 0, switchOf (ident "int" 1) items, ret "int" (ident "int" 2)])
private def setY (n : Nat) : String := assign "int" 2 (lit "int" n)
private def addY (n : Nat) : String :=
  assign "int" 2 (binary "int" "add" (ident "int" 2) (lit "int" n))

private def goal : String := intSwitch [
  caseOf "int" 1, setY 10, breakStmt, caseOf "int" 2, setY 20, caseOf "int" 3, addY 1, breakStmt,
  defaultLabel, setY 7]
private def defaultFirst : String := intSwitch [
  defaultLabel, setY 5, caseOf "int" 1, addY 1, breakStmt, caseOf "int" 2, addY 2]
private def defaultMiddle : String := intSwitch [
  caseOf "int" 1, setY 1, breakStmt, defaultLabel, addY 3, caseOf "int" 2, addY 2, breakStmt,
  caseOf "int" 3, setY 9]
private def defaultLast : String := intSwitch [
  caseOf "int" 1, setY 1, caseOf "int" 2, addY 2, breakStmt, defaultLabel, setY 4]
private def noDefault : String := program "int" (compound [decl "int" 2 3,
  switchOf (ident "int" 1) [caseOf "int" 1, setY 10, breakStmt, caseOf "int" 2, setY 20, breakStmt],
  ret "int" (ident "int" 2)])
private def emptyBody : String := program "int" (compound [decl "int" 2 1,
  switchOf (ident "int" 1) [], ret "int" (ident "int" 2)])
private def deadStatements : String := program "int" (compound [decl "int" 2 1,
  switchOf (ident "int" 1) [setY 2, caseOf "int" 1, setY 3], ret "int" (ident "int" 2)])
private def twoLabels : String := intSwitch [caseOf "int" 1, caseOf "int" 2, setY 6, breakStmt]

/-- `int f(int x) { int r = 0; switch (SELECTOR) { case 5: r = x; } return r; }`. -/
private def selectorOnce (selector : String) : String := program "int" (compound [
  decl "int" 2 0, switchOf selector [caseOf "int" 5, assign "int" 2 (ident "int" 1)],
  ret "int" (ident "int" 2)])
private def postIncrement : String :=
  selectorOnce s!"[\"update\",\"int\",\"post_inc\",1,{q "int"},{ident "int" 1}]"
private def assignedSelector : String :=
  selectorOnce s!"[\"assign\",\"int\",\"set\",1,{q "int"},{ident "int" 1},{
    binary "int" "add" (ident "int" 1) (lit "int" 1)}]"

/-- `T f(T x) { int r = 0; switch (x) { case C: r = 1; break; default: r = 2; } return r; }`. -/
private def converted (t c : String) (n : Nat) : String := program t (compound [
  decl t 2 0,
  switchOf (ident t 1) [caseOf c n, assign t 2 (lit t 1), breakStmt, defaultLabel,
    assign t 2 (lit t 2)],
  ret t (ident t 2)])

/-- `break` leaves the `switch` and `continue` goes to the loop around it. -/
private def inLoop : String :=
  let i := ident "int" 3
  let loop := s!"[\"for\",[\"declarations\",[{decl "int" 3 0}]],{binary "int" "lt" i (ident "int" 1)},[\"update\",\"int\",\"post_inc\",3,{q "int"},{i}],{compound [
    switchOf (binary "int" "bit_and" i (lit "int" 3)) [
      caseOf "int" 0, "[\"continue\"]", caseOf "int" 1, assign "int" 2
        (binary "int" "add" (ident "int" 2) (lit "int" 1)), breakStmt, defaultLabel,
      assign "int" 2 (binary "int" "add" (ident "int" 2) (lit "int" 10))],
    assign "int" 2 (binary "int" "add" (ident "int" 2) (lit "int" 100))]}]"
  program "int" (compound [decl "int" 2 0, loop, ret "int" (ident "int" 2)])

private def run (text : String) (args : List Value) : Option Result :=
  match readProgram text with
  | .error _ => none
  | .ok p => match initial p 0 args with
    | .error fault => some (.error fault)
    | .ok s => match (runSteps p 100000 s).control with
      | .halted r => some r
      | _ => none

private def int (n : Int) : Value := .ofInt .int n
private def ok (n : Int) (t : IntType := .int) : Option Result := some (.ok (.ofInt t n))

private def runs : List (String × String × List Value × Option Result) := [
  -- The matching label starts the run, a missing `break` falls through, `break` ends it.
  ("case 1", goal, [int 1], ok 10), ("fall through", goal, [int 2], ok 21),
  ("case 3 alone", goal, [int 3], ok 1), ("default", goal, [int 4], ok 7),
  ("two labels on one statement", twoLabels, [int 1], ok 6),
  ("two labels on one statement 2", twoLabels, [int 2], ok 6),
  ("two labels on one statement 3", twoLabels, [int 3], ok 0),
  -- `default` is taken when no `case` matches, wherever it stands.
  ("default first, case", defaultFirst, [int 1], ok 1), ("default first, case 2", defaultFirst, [int 2], ok 2),
  ("default first, fall into case 1", defaultFirst, [int 3], ok 6),
  ("default middle, case 1", defaultMiddle, [int 1], ok 1),
  ("default middle, case 2", defaultMiddle, [int 2], ok 2),
  ("default middle, case 3", defaultMiddle, [int 3], ok 9),
  ("default middle, falls into case 2", defaultMiddle, [int 7], ok 5),
  ("default last, falls out of case 1", defaultLast, [int 1], ok 3),
  ("default last, case 2", defaultLast, [int 2], ok 2), ("default last", defaultLast, [int 5], ok 4),
  -- No match and no `default`: control goes past the `switch`.
  ("no default, match", noDefault, [int 2], ok 20), ("no default, no match", noDefault, [int 5], ok 3),
  ("empty body", emptyBody, [int 1], ok 1),
  ("statement before the first label is dead", deadStatements, [int 0], ok 1),
  ("statement before the first label, label hit", deadStatements, [int 1], ok 3),
  -- The controlling expression is evaluated once.
  ("post increment once", postIncrement, [int 5], ok 6), ("post increment no match", postIncrement, [int 4], ok 0),
  ("assigned selector once", assignedSelector, [int 4], ok 5),
  -- A `case` constant converts to the promoted type of the selector.
  ("-1 converts to unsigned", converted "uint" "int" 0xffffffff, [.ofNat .uint 0xffffffff], ok 1 .uint),
  ("-1 is not a smaller unsigned", converted "uint" "int" 0xffffffff, [.ofNat .uint 0x7fffffff], ok 2 .uint),
  ("-1 sign extends to long", converted "long" "int" 0xffffffff, [.ofInt .long (-1)], ok 1 .long),
  ("-1 is not 2^32 - 1 in long", converted "long" "int" 0xffffffff, [.ofNat .long 0xffffffff], ok 2 .long),
  ("-1 converts to unsigned long", converted "ulong" "int" 0xffffffff, [.ofNat .ulong 0xffffffffffffffff], ok 1 .ulong),
  ("a long constant wraps in an int selector", converted "int" "ulong" 0x100000001, [int 1], ok 1),
  ("an unsigned constant wraps to -1", converted "int" "uint" 0xffffffff, [int (-1)], ok 1),
  ("a constant above 2^32 in a long selector", converted "long" "long" 0x100000000, [.ofNat .long 0x100000000], ok 1 .long),
  -- `break` leaves the `switch`; `continue` reaches the loop.
  ("break and continue in a loop", inLoop, [int 4], ok 321)]

/-- A body that the validator accepts or refuses. -/
private def wellFormed : List (String × String × Bool) := [
  ("break in a switch outside a loop", goal, true),
  ("declaration directly in the body", intSwitch [
    "[\"object\",3,\"z\",[\"int\",false],\"none\",null]", caseOf "int" 1, setY 1], false),
  ("continue in a switch outside a loop", intSwitch [caseOf "int" 1, "[\"continue\"]"], false),
  ("break outside a loop and a switch", program "int" (compound [breakStmt, ret "int" (lit "int" 0)]), false),
  ("continue outside a loop", program "int" (compound ["[\"continue\"]", ret "int" (lit "int" 0)]), false),
  ("selector reads an uninitialized local", program "int" (compound [
    "[\"object\",2,\"y\",[\"int\",false],\"none\",null]",
    switchOf (ident "int" 2) [caseOf "int" 1, breakStmt], ret "int" (lit "int" 0)]), false)]

/-! The correct target of `goal`, as the lowering gives it, and mutations of it. -/
private def goalTarget : String := r#"func @f(%arg0: bits<32>) -> (bits<32>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=true, may_unwind=false }
{
^entry(%v0: bits<32>):
    %v1 = const.bits<32> 0
    %v2 = const.bits<32> 1
    %v3 = icmp.eq %v0, %v2
    cond_br %v3, ^b1(%v1), ^b2(%v0, %v1)

^b1(%v4: bits<32>):
    %v5 = const.bits<32> 10
    br ^b7(%v5)

^b2(%v6: bits<32>, %v7: bits<32>):
    %v8 = const.bits<32> 2
    %v9 = icmp.eq %v6, %v8
    cond_br %v9, ^b3(%v7), ^b4(%v6, %v7)

^b3(%v10: bits<32>):
    %v11 = const.bits<32> 20
    br ^b5(%v11)

^b4(%v12: bits<32>, %v13: bits<32>):
    %v14 = const.bits<32> 3
    %v15 = icmp.eq %v12, %v14
    cond_br %v15, ^b5(%v13), ^b6(%v13)

^b5(%v16: bits<32>):
    %v17 = const.bits<32> 1
    %v18 = signed_add_defined %v16, %v17
    ub.assume.signed_overflow %v18
    %v19 = add.bits<32> %v16, %v17
    br ^b7(%v19)

^b6(%v20: bits<32>):
    %v21 = const.bits<32> 7
    br ^b7(%v21)

^b7(%v22: bits<32>):
    ret %v22
}"#

/-- `int f(int x) { switch (x++) { case 0: x = x + 100; break; case 1: x = x + 200; } return x; }` -/
private def postSource : String := program "int" (compound [
  switchOf s!"[\"update\",\"int\",\"post_inc\",1,{q "int"},{ident "int" 1}]" [
    caseOf "int" 0, assign "int" 1 (binary "int" "add" (ident "int" 1) (lit "int" 100)), breakStmt,
    caseOf "int" 1, assign "int" 1 (binary "int" "add" (ident "int" 1) (lit "int" 200))],
  ret "int" (ident "int" 1)])
private def postTarget : String := r#"func @f(%arg0: bits<32>) -> (bits<32>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=true, may_unwind=false }
{
^entry(%v0: bits<32>):
    %v1 = const.bits<32> 1
    %v2 = signed_add_defined %v0, %v1
    ub.assume.signed_overflow %v2
    %v3 = add.bits<32> %v0, %v1
    %v4 = const.bits<32> 0
    %v5 = icmp.eq %v0, %v4
    cond_br %v5, ^b1(%v3), ^b2(%v3, %v0)

^b1(%v6: bits<32>):
    %v7 = const.bits<32> 100
    %v8 = signed_add_defined %v6, %v7
    ub.assume.signed_overflow %v8
    %v9 = add.bits<32> %v6, %v7
    br ^b4(%v9)

^b2(%v10: bits<32>, %v11: bits<32>):
    %v12 = const.bits<32> 1
    %v13 = icmp.eq %v11, %v12
    cond_br %v13, ^b3(%v10), ^b4(%v10)

^b3(%v14: bits<32>):
    %v15 = const.bits<32> 200
    %v16 = signed_add_defined %v14, %v15
    ub.assume.signed_overflow %v16
    %v17 = add.bits<32> %v14, %v15
    br ^b4(%v17)

^b4(%v18: bits<32>):
    ret %v18
}"#

private def replaceOnce (text old new : String) : String :=
  match text.splitOn old with
  | [before, after] => before ++ new ++ after
  | _ => text

/-- A mutation of `base` that must change the text, or it would test nothing. -/
private def mutate (name source base old new : String) : String × String × String × Bool :=
  (name, source, replaceOnce base old new, (base.splitOn old).length == 2)

private def mutants : List (String × String × String × Bool) := [
  (let swapped := replaceOnce (replaceOnce goalTarget "%v2 = const.bits<32> 1" "%v2 = const.bits<32> 2")
    "%v8 = const.bits<32> 2" "%v8 = const.bits<32> 1"
   ("the labels of two cases are swapped", goal, swapped, swapped != goalTarget)),
  mutate "a case is dropped" goal goalTarget "cond_br %v9, ^b3(%v7), ^b4(%v6, %v7)" "br ^b4(%v6, %v7)",
  mutate "a fall through is dropped" goal goalTarget "br ^b5(%v11)" "br ^b7(%v11)",
  mutate "a fall through is added" goal goalTarget "br ^b7(%v5)" "br ^b5(%v5)",
  mutate "a selector that matches no case goes to the wrong default" goal goalTarget
    "cond_br %v15, ^b5(%v13), ^b6(%v13)" "cond_br %v15, ^b5(%v13), ^b1(%v13)",
  -- The constant is not converted to the type of the selector: 2^32 + 1 is compared in 64 bits.
  mutate "a case is compared at the wrong width" goal goalTarget "%v3 = icmp.eq %v0, %v2"
    "%v30 = sext.bits<64> %v0\n    %v31 = const.bits<64> 4294967297\n    %v3 = icmp.eq %v30, %v31",
  mutate "the selector is evaluated twice" postSource postTarget
    "%v13 = icmp.eq %v11, %v12" "%v13 = icmp.eq %v10, %v12"]

/-- 0: a text does not read, 1: the checker refuses the pair, 2: the checker accepts it. -/
private def status (source target : String) : Nat :=
  match readProgram source, IR.Reader.readProgram target with
  | .ok s, .ok t => if (Symbolic.checkSourceTargetPair s t .finite).isSome then 2 else 1
  | _, _ => 0

def switchSelfTest : IO UInt32 := do
  let mut failures := 0
  for (name, text, args, expected) in runs do
    if (readProgram text).toOption.bind (fun p => (checkWellFormed p).toOption) |>.isNone then
      IO.eprintln s!"switch fixture refused by the validator: {name}"
      failures := failures + 1
    if run text args != expected then
      IO.eprintln s!"switch run mismatch: {name}: {reprStr (run text args)}"
      failures := failures + 1
  for (name, text, expected) in wellFormed do
    let accepted := match readProgram text with
      | .ok p => (checkWellFormed p).toOption.isSome
      | .error _ => false
    if accepted != expected then
      IO.eprintln s!"switch well-formedness mismatch: {name}"
      failures := failures + 1
  -- The correct targets are accepted: a check of mutants means nothing otherwise.
  if status goal goalTarget != 2 || status postSource postTarget != 2 then
    IO.eprintln "switch target refused: the correct EvoIR is not accepted"
    failures := failures + 1
  for (name, source, target, changed) in mutants do
    if !changed then
      IO.eprintln s!"switch mutation did not change the target: {name}"
      failures := failures + 1
    match status source target with
    | 1 => pure ()
    | 0 =>
      IO.eprintln s!"switch mutant does not read: {name}"
      failures := failures + 1
    | _ =>
      IO.eprintln s!"switch mutant accepted: {name}"
      failures := failures + 1
  if failures == 0 then
    IO.println s!"{runs.length} switch runs, {wellFormed.length} validator cases and {mutants.length} refused mutants pass (no compilation claim)"
    return 0
  return 1

end EvoIR.Core.Source.SwitchTests
