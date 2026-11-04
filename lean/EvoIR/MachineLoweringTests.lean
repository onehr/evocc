import EvoIR.MachineLowering
import EvoIR.MachineReader

/-! The public proof-producing path checks both actual machine boundaries.
The same tests exercise scalar-only and memory/world-bearing signatures.
Mutation refusal is not counted as a successful program proof. -/
namespace EvoIR.Machine.LoweringTests

private def r (id : Nat) : VReg := ⟨id, .gpr32⟩
private def effects : Core.IR.Effects := ⟨false, false, false, false, false, false, false, false⟩
private def parameters : List Core.Source.Parameter := [⟨0, ⟨.uint, false⟩, .none⟩]

private def source (tokens : Bool) : Core.IR.Program := ⟨[
  ⟨"identity", [.bits 32] ++ if tokens then [.memory, .world] else [],
    [.bits 32] ++ if tokens then [.memory, .world] else [], false, effects,
    [⟨"entry", [⟨0, .bits 32⟩] ++ if tokens then [⟨3, .memory⟩, ⟨4, .world⟩] else [],
      [⟨[⟨1, .bits 32⟩], .constant 32 0, []⟩,
       ⟨[⟨2, .bits 32⟩], .scalar (.bin .add 32), [0, 1]⟩],
      .return ([2] ++ if tokens then [3, 4] else [])⟩]⟩]⟩

private def before : Program := ⟨[⟨"identity", [⟨0, [r 0],
  [.movImm (r 1) 0, .binary .add (r 2) (r 0) (r 1) .w, .movImm (r 9) 42],
  .ret [r 2]⟩]⟩]⟩

private def after (op : BinOp := .add) (immediate : Nat := 0) : Program := ⟨[⟨"identity", [⟨0, [r 0],
  [.movImm (r 1) immediate, .binary op (r 2) (r 0) (r 1) .w], .ret [r 2]⟩]⟩]⟩

private def accepted (tokens : Bool) : Option (CheckedLowering (source tokens) before (after)
    "identity" parameters .uint) :=
  checkLowering (source tokens) before (after) "identity" parameters .uint

example : (accepted false).isSome = true := by decide
example : (accepted true).isSome = true := by decide
example : (checkLowering (source true) before (after .mul)
    "identity" parameters .uint).isSome = false := by decide
example : (checkLowering (source true) before (after .add 1)
    "identity" parameters .uint).isSome = false := by decide
example : (checkLowering (source true) (after .add 1) (after .add 1)
    "identity" parameters .uint).isSome = false := by decide
example : (checkLoweringWithPlan (source true) before (after)
    "identity" parameters .uint ⟨[]⟩).isSome = false := by decide

/-- No concrete argument list is enumerated. The executable checker returns
a kernel-proved relation covering every typed argument and unbounded runs. -/
theorem identity_all_inputs (tokens : Bool) (values : List Core.Source.Value)
    (typed : values.map Core.Source.Value.type = [.uint]) :
    ∃ sourceEntry targetEntry,
      Core.IR.initial (source tokens) "identity" (loweringArguments tokens values) = .ok sourceEntry ∧
      initial (after) "identity" (values.map sourceArgument) = .ok targetEntry ∧
      IRToMachineRefines (source tokens) (after) .uint sourceEntry targetEntry := by
  cases tokens with
  | false =>
    have found : (accepted false).isSome = true := by decide
    cases result : accepted false with
    | none => simp [result] at found
    | some proof =>
      have noTokens : proof.tokens = false := by
        have checked : (accepted false).map CheckedLowering.tokens = some false := by decide
        simpa [result] using checked
      simpa only [noTokens] using proof.checked values (values.map EvoIR.Machine.sourceArgument) typed (EvoIR.Machine.source_arguments_related values)
  | true =>
    have found : (accepted true).isSome = true := by decide
    cases result : accepted true with
    | none => simp [result] at found
    | some proof =>
      have withTokens : proof.tokens = true := by
        have checked : (accepted true).map CheckedLowering.tokens = some true := by decide
        simpa [result] using checked
      simpa only [withTokens] using proof.checked values (values.map EvoIR.Machine.sourceArgument) typed (EvoIR.Machine.source_arguments_related values)

#print axioms identity_all_inputs
#print axioms lowerScalarPair
#print axioms lowerTokenPair

private def deadSource (returnDead := false) : Core.IR.Program := ⟨[
  ⟨"carry", [.bits 32, .memory, .world], [.bits 32, .memory, .world], false, effects,
    [⟨"entry", [⟨0, .bits 32⟩, ⟨1, .memory⟩, ⟨2, .world⟩],
      [⟨[⟨3, .bits 32⟩], .uninitialized (.bits 32), []⟩],
      .branch ⟨"next", [0, 3, 1, 2]⟩⟩,
     ⟨"next", [⟨4, .bits 32⟩, ⟨5, .bits 32⟩, ⟨6, .memory⟩, ⟨7, .world⟩], [],
      .return [if returnDead then 5 else 4, 6, 7]⟩]⟩]⟩

private def deadBefore : Program := ⟨[⟨"carry", [
  ⟨0, [r 0], [.movImm (r 1) 0], .b 1 [r 0, r 1]⟩,
  ⟨1, [r 2, r 3], [], .ret [r 2]⟩]⟩]⟩

private def deadAfter (wrongReturn := false) : Program := ⟨[⟨"carry", [
  ⟨0, [r 0], (if wrongReturn then [.movImm (r 4) 0] else []), .b 1 []⟩,
  ⟨1, [], [], .ret [if wrongReturn then r 4 else r 0]⟩]⟩]⟩

private def deadChecked : Option (CheckedLowering (deadSource) deadBefore (deadAfter)
    "carry" parameters .uint) :=
  checkLowering (deadSource) deadBefore (deadAfter) "carry" parameters .uint

example : deadChecked.isSome = true := by decide
example : (checkLowering (deadSource true) deadBefore (deadAfter)
    "carry" parameters .uint).isNone = true := by decide
example : (checkLowering (deadSource) deadBefore (deadAfter true)
    "carry" parameters .uint).isNone = true := by decide

/-- Poison is not equated to zero. The original entry is retained, and the
normalization proof establishes that the complete edge vector carries a value
which cannot affect any executed operand or observation. -/
theorem dead_placeholder_all_inputs (values : List Core.Source.Value)
    (typed : values.map Core.Source.Value.type = [.uint]) :
    ∃ sourceEntry targetEntry,
      Core.IR.initial (deadSource) "carry" (loweringArguments true values) = .ok sourceEntry ∧
      initial (deadAfter) "carry" (values.map sourceArgument) = .ok targetEntry ∧
      IRToMachineRefines (deadSource) (deadAfter) .uint sourceEntry targetEntry := by
  have accepted : deadChecked.isSome = true := by decide
  cases found : deadChecked with
  | none => simp [found] at accepted
  | some proof =>
    have tokens : proof.tokens = true := by
      have checked : deadChecked.map CheckedLowering.tokens = some true := by decide
      simpa [found] using checked
    simpa only [tokens] using proof.checked values (values.map EvoIR.Machine.sourceArgument) typed (EvoIR.Machine.source_arguments_related values)

/-! Two forms that the selection writes in another order than EvoIR does, on the
output of the compiler. `7u & a` is `and a, #7`: the immediate is second. `(long)(int)a`
truncates to the low half, in a register of 32 bits, and extends it. -/

private def maskSource := r#"["core-v1","aarch64-unknown-linux-gnu","checked",[0],[["function",0,"cl",["uint",false],false,[["parameter",1,["uint",false],"none"]],["compound",[["return",["uint",false],["binary","uint","bit_and",["lit","uint","00000007"],["ident","uint",1]]]]]]]]"#
private def maskTarget := r#"func @cl(%arg0: bits<32>) -> (bits<32>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: bits<32>):
    %v1 = const.bits<32> 7
    %v2 = and.bits<32> %v1, %v0
    ret %v2
}"#
private def maskSsa := r#"["core-mir-v1","aarch64-unknown-linux-gnu","checked","ssa",[["cl",[[0,[[0,"gpr32"]],[["mov_imm",[1,"gpr32"],7],["binary_imm","and",[2,"gpr32"],[0,"gpr32"],7,"w"]],["ret",[[2,"gpr32"]]]]]]]]"#
private def maskPost := r#"["core-mir-v1","aarch64-unknown-linux-gnu","checked","post-ssa",[["cl",[[0,[[0,"gpr32"]],[["binary_imm","and",[2,"gpr32"],[0,"gpr32"],7,"w"]],["ret",[[2,"gpr32"]]]]]]]]"#

private def narrowSource := r#"["core-v1","aarch64-unknown-linux-gnu","checked",[0],[["function",0,"f",["long",false],false,[["parameter",1,["long",false],"none"],["parameter",2,["long",false],"none"]],["compound",[["object",3,"r",["long",false],"none",["store_scalar",["long",false],["cast","int",["int",false],["ident","long",1]]]],["return",["long",false],["ident","long",3]]]]]]]"#
private def narrowTarget := r#"func @f(%arg0: bits<64>, %arg1: bits<64>) -> (bits<64>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: bits<64>, %v1: bits<64>):
    %v2 = trunc.bits<32> %v0
    %v3 = sext.bits<64> %v2
    ret %v3
}"#
private def narrowSsa := r#"["core-mir-v1","aarch64-unknown-linux-gnu","checked","ssa",[["f",[[0,[[0,"gpr64"],[1,"gpr64"]],[["mov",[2,"gpr32"],[0,"gpr64"]],["extend","sxtw",[3,"gpr64"],[2,"gpr32"]]],["ret",[[3,"gpr64"]]]]]]]]"#
private def narrowPost := r#"["core-mir-v1","aarch64-unknown-linux-gnu","checked","post-ssa",[["f",[[0,[[0,"gpr64"],[1,"gpr64"]],[["mov",[2,"gpr32"],[0,"gpr64"]],["extend","sxtw",[3,"gpr64"],[2,"gpr32"]]],["ret",[[3,"gpr64"]]]]]]]]"#

private def lowers (source target ssa post : String) : Bool := Id.run do
  let .ok program := Core.Source.readProgram source | return false
  let [entry] := program.entries | return false
  let some function := program.functions.find? (·.symbol == entry) | return false
  let .ok ir := Core.IR.Reader.readProgram target | return false
  let .ok (.ssa, ssa) := Reader.readProgram ssa | return false
  let .ok (.postSSA, post) := Reader.readProgram post | return false
  return (checkLowering ir ssa post function.name function.parameters function.returnType.type).isSome

/-- A control that changes text which is not there fails, so no control is vacuous. -/
private def refuses (source target ssa post : String)
    (edits : List (String × String × String)) : Bool := Id.run do
  let mut texts := [target, ssa, post]
  for (which, before, after) in edits do
    let index := if which == "ir" then 0 else if which == "ssa" then 1 else 2
    let text := texts[index]!
    if !text.contains before then return false
    texts := texts.set index (text.replace before after)
  return !lowers source texts[0]! texts[1]! texts[2]!

def loweringTextSelfTest : IO UInt32 := do
  let mask (edits : List (String × String × String)) :=
    refuses maskSource maskTarget maskSsa maskPost edits
  let narrow (edits : List (String × String × String)) :=
    refuses narrowSource narrowTarget narrowSsa narrowPost edits
  let controls := [
    ("immediate second for a constant first", lowers maskSource maskTarget maskSsa maskPost),
    ("immediate second for a constant second",
      lowers maskSource (maskTarget.replace "and.bits<32> %v1, %v0" "and.bits<32> %v0, %v1") maskSsa maskPost),
    ("truncation and sign extension of the low half", lowers narrowSource narrowTarget narrowSsa narrowPost),
    ("another operation refuses", mask [("ir", "and.bits<32>", "or.bits<32>")]),
    ("a subtraction is not commuted", mask [("ir", "and.bits<32>", "sub.bits<32>")]),
    ("another immediate refuses", mask [("ssa", "7,\"w\"", "8,\"w\""), ("post", "7,\"w\"", "8,\"w\"")]),
    ("another machine operation refuses",
      mask [("ssa", "\"and\"", "\"orr\""), ("post", "\"and\"", "\"orr\"")]),
    ("zero extension of the low half refuses", narrow [("ir", "sext.bits<64>", "zext.bits<64>")]),
    ("extension of the low 16 bits refuses",
      narrow [("ssa", "sxtw", "sxth"), ("post", "sxtw", "sxth")]),
    ("truncation to another width refuses", narrow [("ir", "trunc.bits<32>", "trunc.bits<16>")])]
  let mut failures : UInt32 := 0
  for (name, passed) in controls do
    if !passed then
      IO.eprintln s!"lowering text control failed: {name}"
      failures := failures + 1
  if failures == 0 then IO.println s!"{controls.length} lowering controls on the output of the compiler pass"
  return failures

#print axioms lowerNormalizedPair
#print axioms dead_placeholder_all_inputs

end EvoIR.Machine.LoweringTests
