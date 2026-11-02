import EvoIR.MachineSelectionTokenFunction

/-! Narrow values in registers at the edges of a cyclic CFG. The selection leaves the bits
above a narrow width as they are, and it removes an extension when every incoming register
of a join holds fewer bits (`integer_width.rs`). The hand-made EvoIR and MIR below have both
forms. A refused form changes the result for some input: it reads the bits above the width of a
raw register, extends a value with the wrong sign or width, passes a register whose low bits
differ from the IR value, or keeps a register whose bound is wrong. -/
namespace EvoIR.Core.Symbolic.MachineSelection.NarrowCFGTests

open EvoIR.Machine.WidthFacts

private def effects : IR.Effects := ⟨false, false, false, false, false, false, false, false⟩
private def reg (id : Nat) : EvoIR.Machine.VReg := ⟨id, .gpr32⟩
private def flag (id : Nat) : EvoIR.Machine.VReg := ⟨id, .flags⟩
private def parameters : List Source.Parameter := [⟨0, ⟨.uint, false⟩, .none⟩]

/-! A byte that a loop adds to: the register is raw, and the exit extends it. -/

private def byteLoopSource (exit : List IR.Instruction) (results : List Nat) : IR.Function :=
  ⟨"bytes", [.bits 32], [.bits 32], false, effects, [
    ⟨"entry", [⟨0, .bits 32⟩], [⟨[⟨1, .bits 8⟩], .constant 8 0, []⟩], .branch ⟨"loop", [0, 1]⟩⟩,
    ⟨"loop", [⟨2, .bits 32⟩, ⟨3, .bits 8⟩], [
      ⟨[⟨4, .bits 32⟩], .constant 32 0, []⟩,
      ⟨[⟨5, .bits 1⟩], .scalar (.cmp .ne 32), [2, 4]⟩],
      .conditional 5 ⟨"step", [2, 3]⟩ ⟨"exit", [3]⟩⟩,
    ⟨"step", [⟨6, .bits 32⟩, ⟨7, .bits 8⟩], [
      ⟨[⟨8, .bits 32⟩], .constant 32 1, []⟩,
      ⟨[⟨9, .bits 32⟩], .scalar (.bin .sub 32), [6, 8]⟩,
      ⟨[⟨10, .bits 32⟩], .constant 32 3, []⟩,
      ⟨[⟨11, .bits 32⟩], .scalar (.cast .zext 8 32), [7]⟩,
      ⟨[⟨16, .bits 32⟩], .scalar (.bin .add 32), [11, 10]⟩,
      ⟨[⟨17, .bits 8⟩], .scalar (.cast .trunc 32 8), [16]⟩], .branch ⟨"loop", [9, 17]⟩⟩,
    ⟨"exit", [⟨12, .bits 8⟩], exit, .return results⟩]⟩

/-- The exit returns the byte widened to 32 bits. -/
private def byteLoop : IR.Function :=
  byteLoopSource [⟨[⟨13, .bits 32⟩], .scalar (.cast .zext 8 32), [12]⟩] [13]

/-- The exit tests the byte against zero. -/
private def byteTest : IR.Function :=
  byteLoopSource [
    ⟨[⟨13, .bits 8⟩], .constant 8 0, []⟩,
    ⟨[⟨14, .bits 1⟩], .scalar (.cmp .ne 8), [12, 13]⟩,
    ⟨[⟨15, .bits 32⟩], .scalar (.cast .zext 1 32), [14]⟩] [15]

private def byteLoopTarget (exit : List EvoIR.Machine.Instruction) (result : Nat) (step : Nat := 3) :
    EvoIR.Machine.Function :=
  ⟨"bytes", [
    ⟨0, [reg 0], [.movImm (reg 1) 0], .b 1 [reg 0, reg 1]⟩,
    ⟨1, [reg 2, reg 3], [.cmpImm (flag 4) (reg 2) 0 .w],
      .bCond (flag 4) .ne 2 [reg 2, reg 3] 3 [reg 3]⟩,
    ⟨2, [reg 6, reg 7], [.binaryImm .sub (reg 9) (reg 6) 1 .w, .extend .uxtb (reg 10) (reg 7),
      .binaryImm .add (reg 11) (reg 10) step .w], .b 1 [reg 9, reg 11]⟩,
    ⟨3, [reg 12], exit, .ret [reg result]⟩]⟩

/-- The exit extends the register, or does what `extension` says. -/
private def widened (extension : Option EvoIR.Machine.ExtOp := some .uxtb) (step : Nat := 3) :
    EvoIR.Machine.Function :=
  byteLoopTarget [match extension with
    | some op => .extend op (reg 13) (reg 12)
    | none => .mov (reg 13) (reg 12)] 13 step

private def tested (extension : Option EvoIR.Machine.ExtOp := some .uxtb) : EvoIR.Machine.Function :=
  byteLoopTarget [
    (match extension with
      | some op => .extend op (reg 13) (reg 12)
      | none => .mov (reg 13) (reg 12)),
    .cmpImm (flag 14) (reg 13) 0 .w, .cset (reg 15) (flag 14) .ne] 15

private def loopPoints : List (String × Nat) := [("entry", 0), ("loop", 1), ("step", 2), ("exit", 3)]

/-! A byte that a mask fixes to eight bits: the register is the zero extension. -/

private def maskedSource : IR.Function :=
  ⟨"masked", [.bits 32], [.bits 32], false, effects, [
    ⟨"entry", [⟨0, .bits 32⟩], [
      ⟨[⟨1, .bits 32⟩], .constant 32 255, []⟩,
      ⟨[⟨2, .bits 32⟩], .scalar (.bin .and 32), [0, 1]⟩,
      ⟨[⟨3, .bits 8⟩], .scalar (.cast .trunc 32 8), [2]⟩,
      ⟨[⟨4, .bits 32⟩], .constant 32 5, []⟩,
      ⟨[⟨5, .bits 1⟩], .scalar (.cmp .slt 32), [4, 0]⟩],
      .conditional 5 ⟨"seven", [3]⟩ ⟨"keep", [3]⟩⟩,
    ⟨"seven", [⟨6, .bits 8⟩], [⟨[⟨7, .bits 8⟩], .constant 8 7, []⟩], .branch ⟨"join", [7]⟩⟩,
    ⟨"keep", [⟨8, .bits 8⟩], [], .branch ⟨"join", [8]⟩⟩,
    ⟨"join", [⟨9, .bits 8⟩], [⟨[⟨10, .bits 32⟩], .scalar (.cast .zext 8 32), [9]⟩], .return [10]⟩]⟩

private def maskedTarget (mask : Nat := 255) : EvoIR.Machine.Function :=
  ⟨"masked", [
    ⟨0, [reg 0], [.binaryImm .and (reg 1) (reg 0) mask .w, .cmpImm (flag 2) (reg 0) 5 .w],
      .bCond (flag 2) .le 2 [reg 1] 1 [reg 1]⟩,
    ⟨1, [reg 3], [.movImm (reg 4) 7], .b 3 [reg 4]⟩,
    ⟨2, [reg 5], [], .b 3 [reg 5]⟩,
    ⟨3, [reg 6], [], .ret [reg 6]⟩]⟩

private def maskedPoints : List (String × Nat) := [("entry", 0), ("seven", 1), ("keep", 2), ("join", 3)]

/-! A 32-bit join of a constant and a byte. The selection drops the cut back to eight bits
because both incoming registers hold at most eight bits: a bound below the width. -/

private def rangeSource : IR.Function :=
  ⟨"range", [.bits 32], [.bits 32], false, effects, [
    ⟨"entry", [⟨0, .bits 32⟩], [
      ⟨[⟨1, .bits 32⟩], .constant 32 5, []⟩,
      ⟨[⟨2, .bits 1⟩], .scalar (.cmp .slt 32), [1, 0]⟩],
      .conditional 2 ⟨"big", []⟩ ⟨"small", [0]⟩⟩,
    ⟨"big", [], [⟨[⟨3, .bits 32⟩], .constant 32 7, []⟩], .branch ⟨"join", [3]⟩⟩,
    ⟨"small", [⟨4, .bits 32⟩], [
      ⟨[⟨5, .bits 8⟩], .scalar (.cast .trunc 32 8), [4]⟩,
      ⟨[⟨6, .bits 32⟩], .scalar (.cast .zext 8 32), [5]⟩], .branch ⟨"join", [6]⟩⟩,
    ⟨"join", [⟨7, .bits 32⟩], [
      ⟨[⟨8, .bits 8⟩], .scalar (.cast .trunc 32 8), [7]⟩,
      ⟨[⟨9, .bits 32⟩], .scalar (.cast .zext 8 32), [8]⟩], .return [9]⟩]⟩

private def rangeTarget (small : EvoIR.Machine.Instruction := .extend .uxtb (reg 4) (reg 3)) :
    EvoIR.Machine.Function :=
  ⟨"range", [
    ⟨0, [reg 0], [.cmpImm (flag 1) (reg 0) 5 .w], .bCond (flag 1) .le 2 [reg 0] 1 []⟩,
    ⟨1, [], [.movImm (reg 2) 7], .b 3 [reg 2]⟩,
    ⟨2, [reg 3], [small], .b 3 [reg 4]⟩,
    ⟨3, [reg 5], [], .ret [reg 5]⟩]⟩

private def rangePoints : List (String × Nat) := [("entry", 0), ("big", 1), ("small", 2), ("join", 3)]

/-! One block with two bytes: the first is masked, the second is raw. -/

private def mixedSource : IR.Function :=
  ⟨"mixed", [.bits 32], [.bits 32], false, effects, [
    ⟨"entry", [⟨0, .bits 32⟩], [
      ⟨[⟨1, .bits 32⟩], .constant 32 255, []⟩,
      ⟨[⟨2, .bits 32⟩], .scalar (.bin .and 32), [0, 1]⟩,
      ⟨[⟨3, .bits 8⟩], .scalar (.cast .trunc 32 8), [2]⟩,
      ⟨[⟨4, .bits 8⟩], .scalar (.cast .trunc 32 8), [0]⟩], .branch ⟨"join", [3, 4]⟩⟩,
    ⟨"join", [⟨5, .bits 8⟩, ⟨6, .bits 8⟩], [
      ⟨[⟨7, .bits 32⟩], .scalar (.cast .zext 8 32), [5]⟩,
      ⟨[⟨8, .bits 32⟩], .scalar (.cast .zext 8 32), [6]⟩,
      ⟨[⟨9, .bits 32⟩], .scalar (.bin .add 32), [7, 8]⟩], .return [9]⟩]⟩

/-- The raw byte is extended, or used as it is. -/
private def mixedTarget (extendRaw : Bool := true) : EvoIR.Machine.Function :=
  ⟨"mixed", [
    ⟨0, [reg 0], [.binaryImm .and (reg 1) (reg 0) 255 .w], .b 1 [reg 1, reg 0]⟩,
    ⟨1, [reg 2, reg 3],
      if extendRaw then [.extend .uxtb (reg 4) (reg 3), .binary .add (reg 5) (reg 2) (reg 4) .w]
      else [.binary .add (reg 5) (reg 2) (reg 3) .w], .ret [reg 5]⟩]⟩

private def mixedPoints : List (String × Nat) := [("entry", 0), ("join", 1)]

/-! A one-bit join. -/

private def booleanSource : IR.Function :=
  ⟨"boolean", [.bits 32], [.bits 32], false, effects, [
    ⟨"entry", [⟨0, .bits 32⟩], [
      ⟨[⟨1, .bits 32⟩], .constant 32 0, []⟩,
      ⟨[⟨2, .bits 1⟩], .scalar (.cmp .ne 32), [0, 1]⟩],
      .conditional 2 ⟨"yes", []⟩ ⟨"no", []⟩⟩,
    ⟨"yes", [], [⟨[⟨3, .bits 1⟩], .constant 1 1, []⟩], .branch ⟨"join", [3]⟩⟩,
    ⟨"no", [], [⟨[⟨4, .bits 1⟩], .constant 1 0, []⟩], .branch ⟨"join", [4]⟩⟩,
    ⟨"join", [⟨5, .bits 1⟩], [⟨[⟨6, .bits 32⟩], .scalar (.cast .zext 1 32), [5]⟩], .return [6]⟩]⟩

private def booleanTarget (yes : Nat := 1) : EvoIR.Machine.Function :=
  ⟨"boolean", [
    ⟨0, [reg 0], [.cmpImm (flag 1) (reg 0) 0 .w], .bCond (flag 1) .ne 1 [] 2 []⟩,
    ⟨1, [], [.movImm (reg 2) yes], .b 3 [reg 2]⟩,
    ⟨2, [], [.movImm (reg 3) 0], .b 3 [reg 3]⟩,
    ⟨3, [reg 4], [], .ret [reg 4]⟩]⟩

private def booleanPoints : List (String × Nat) := [("entry", 0), ("yes", 1), ("no", 2), ("join", 3)]

/-! A one-bit register that a loop carries beside a raw byte. The compiler cannot show that the
bit register holds one bit, so it is raw too, and `tbnz` tests its bit 0. -/

private def bitLoopSource : IR.Function :=
  ⟨"bitloop", [.bits 32], [.bits 32], false, effects, [
    ⟨"entry", [⟨0, .bits 32⟩], [
      ⟨[⟨1, .bits 32⟩], .constant 32 0, []⟩,
      ⟨[⟨2, .bits 1⟩], .scalar (.cmp .ne 32), [0, 1]⟩,
      ⟨[⟨3, .bits 8⟩], .constant 8 0, []⟩], .branch ⟨"loop", [2, 3]⟩⟩,
    ⟨"loop", [⟨4, .bits 1⟩, ⟨5, .bits 8⟩], [], .conditional 4 ⟨"step", [4, 5]⟩ ⟨"exit", [5]⟩⟩,
    ⟨"step", [⟨6, .bits 1⟩, ⟨7, .bits 8⟩], [
      ⟨[⟨8, .bits 32⟩], .scalar (.cast .zext 8 32), [7]⟩,
      ⟨[⟨9, .bits 32⟩], .constant 32 3, []⟩,
      ⟨[⟨10, .bits 32⟩], .scalar (.bin .add 32), [8, 9]⟩,
      ⟨[⟨11, .bits 8⟩], .scalar (.cast .trunc 32 8), [10]⟩], .branch ⟨"loop", [6, 11]⟩⟩,
    ⟨"exit", [⟨12, .bits 8⟩], [⟨[⟨13, .bits 32⟩], .scalar (.cast .zext 8 32), [12]⟩], .return [13]⟩]⟩

/-- The test reads bit 0 of the register `tested`; `inverse` swaps the sense and the successors. -/
private def bitLoopTarget (tested : Nat := 4) (inverse : Bool := false) : EvoIR.Machine.Function :=
  ⟨"bitloop", [
    ⟨0, [reg 0], [.cmpImm (flag 1) (reg 0) 0 .w, .cset (reg 2) (flag 1) .ne, .movImm (reg 3) 0],
      .b 1 [reg 2, reg 3]⟩,
    ⟨1, [reg 4, reg 5], [],
      if inverse then .tb false (reg tested) 0 3 [reg 5] 2 [reg 4, reg 5]
      else .tb true (reg tested) 0 2 [reg 4, reg 5] 3 [reg 5]⟩,
    ⟨2, [reg 6, reg 7], [.extend .uxtb (reg 8) (reg 7), .binaryImm .add (reg 9) (reg 8) 3 .w],
      .b 1 [reg 6, reg 9]⟩,
    ⟨3, [reg 10], [.extend .uxtb (reg 11) (reg 10)], .ret [reg 11]⟩]⟩

private def bitLoopPoints : List (String × Nat) := [("entry", 0), ("loop", 1), ("step", 2), ("exit", 3)]

/-! The byte loop again, now with the memory and world tokens of a function that calls. -/

private def tokenLoop : IR.Program := ⟨[
  ⟨"bytes", [.bits 32, .memory, .world], [.bits 32, .memory, .world], false, effects, [
    ⟨"entry", [⟨0, .bits 32⟩, ⟨1, .memory⟩, ⟨2, .world⟩],
      [⟨[⟨3, .bits 8⟩], .constant 8 0, []⟩], .branch ⟨"loop", [0, 3, 1, 2]⟩⟩,
    ⟨"loop", [⟨10, .bits 32⟩, ⟨11, .bits 8⟩, ⟨12, .memory⟩, ⟨13, .world⟩], [
      ⟨[⟨14, .bits 32⟩], .constant 32 0, []⟩,
      ⟨[⟨15, .bits 1⟩], .scalar (.cmp .ne 32), [10, 14]⟩],
      .conditional 15 ⟨"step", [10, 11, 12, 13]⟩ ⟨"exit", [11, 12, 13]⟩⟩,
    ⟨"step", [⟨20, .bits 32⟩, ⟨21, .bits 8⟩, ⟨22, .memory⟩, ⟨23, .world⟩], [
      ⟨[⟨24, .bits 32⟩], .constant 32 1, []⟩,
      ⟨[⟨25, .bits 32⟩], .scalar (.bin .sub 32), [20, 24]⟩,
      ⟨[⟨26, .bits 32⟩], .constant 32 3, []⟩,
      ⟨[⟨27, .bits 32⟩], .scalar (.cast .zext 8 32), [21]⟩,
      ⟨[⟨28, .bits 32⟩], .scalar (.bin .add 32), [27, 26]⟩,
      ⟨[⟨29, .bits 8⟩], .scalar (.cast .trunc 32 8), [28]⟩], .branch ⟨"loop", [25, 29, 22, 23]⟩⟩,
    ⟨"exit", [⟨30, .bits 8⟩, ⟨31, .memory⟩, ⟨32, .world⟩],
      [⟨[⟨33, .bits 32⟩], .scalar (.cast .zext 8 32), [30]⟩], .return [33, 31, 32]⟩]⟩]⟩

private def scalarAccepted (source : IR.Function) (target : EvoIR.Machine.Function)
    (points : List (String × Nat)) (hinted : Option Bool := none) : Bool :=
  match hinted with
  | none => (scalarFunctionPair ⟨[source]⟩ ⟨[target]⟩ source.name parameters .uint points).isSome
  | some hinted =>
    (scalarFunctionPairWith ⟨[source]⟩ ⟨[target]⟩ source.name parameters .uint points hinted).isSome

private def tokenAccepted (target : EvoIR.Machine.Function) : Bool :=
  (tokenFunctionPair tokenLoop ⟨[target]⟩ "bytes" parameters .uint loopPoints).isSome

def narrowCFGSelfTest : IO UInt32 := do
  let loop := knownBits (widened)
  let masked := knownBits (maskedTarget)
  let range := knownBits (rangeTarget)
  let boolean := knownBits (booleanTarget)
  let controls := [
    -- Width facts of the MIR.
    ("a raw counter holds all 32 bits", loop.bound (reg 3) == 32 && loop.bound (reg 12) == 32),
    ("a masked join holds 8 bits", masked.bound (reg 5) == 8 && masked.bound (reg 6) == 8),
    ("a constant and an extended byte hold 8 bits", range.bound (reg 5) == 8),
    ("a join of one-bit constants holds 1 bit", boolean.bound (reg 4) == 1),
    ("the bound of a byte parameter is its width, or raw",
      parameterBound masked 8 (reg 6) == 8 && parameterBound loop 8 (reg 3) == 64),
    ("the bound of a native parameter stays at its width or below",
      parameterBound loop 32 (reg 2) == 32 && parameterBound range 32 (reg 5) == 8),
    -- A raw byte: the exit extends it. The exact relation refuses it, the bounds accept it.
    ("raw byte loop, uxtb at the exit", scalarAccepted byteLoop (widened) loopPoints),
    ("raw byte loop: the exact relation refuses it", !scalarAccepted byteLoop (widened) loopPoints (some false)),
    ("raw byte loop: the bounds accept it", scalarAccepted byteLoop (widened) loopPoints (some true)),
    ("no extension reads the bits above the byte", !scalarAccepted byteLoop (widened none) loopPoints),
    ("a signed extension of an unsigned byte refuses", !scalarAccepted byteLoop (widened (some .sxtb)) loopPoints),
    ("an extension of 16 bits refuses", !scalarAccepted byteLoop (widened (some .uxth)) loopPoints),
    ("an edge with other low bits refuses", !scalarAccepted byteLoop (widened (some .uxtb) 4) loopPoints),
    ("a missing exit refuses", !scalarAccepted byteLoop (widened) (loopPoints.take 3)),
    -- The byte is tested against zero.
    ("raw byte tested after uxtb", scalarAccepted byteTest (tested) loopPoints),
    ("a compare that drops the uxtb reads the bits above the byte", !scalarAccepted byteTest (tested none) loopPoints),
    ("a sign extension keeps a byte zero, so the zero test accepts it",
      scalarAccepted byteTest (tested (some .sxtb)) loopPoints),
    ("a zero test after the extension of 16 bits refuses",
      !scalarAccepted byteTest (tested (some .uxth)) loopPoints),
    -- A masked byte: the register is its zero extension.
    ("masked join, no extension", scalarAccepted maskedSource (maskedTarget) maskedPoints),
    ("masked join: the exact relation accepts it", scalarAccepted maskedSource (maskedTarget) maskedPoints (some false)),
    ("a mask of 12 bits leaves bits above the byte", !scalarAccepted maskedSource (maskedTarget 4095) maskedPoints),
    -- A bound below the width.
    ("32-bit join of a constant and a byte", scalarAccepted rangeSource (rangeTarget) rangePoints),
    ("32-bit join: the exact relation refuses it", !scalarAccepted rangeSource (rangeTarget) rangePoints (some false)),
    ("32-bit join: the unextended path refuses", !scalarAccepted rangeSource (rangeTarget (.mov (reg 4) (reg 3))) rangePoints),
    -- Two bytes with different bounds in one block.
    ("a masked byte and a raw byte", scalarAccepted mixedSource (mixedTarget) mixedPoints),
    ("the raw byte used as it is refuses", !scalarAccepted mixedSource (mixedTarget false) mixedPoints),
    -- A one-bit join.
    ("one-bit join of constants", scalarAccepted booleanSource (booleanTarget) booleanPoints),
    ("a one-bit register with a second bit refuses", !scalarAccepted booleanSource (booleanTarget 3) booleanPoints),
    ("a one-bit register with other low bits refuses", !scalarAccepted booleanSource (booleanTarget 2) booleanPoints),
    -- A raw bit beside a raw byte, tested by tbnz.
    ("tbnz tests bit 0 of a raw bit register", scalarAccepted bitLoopSource (bitLoopTarget) bitLoopPoints),
    ("tbnz: the exact relation refuses the raw byte", !scalarAccepted bitLoopSource (bitLoopTarget) bitLoopPoints (some false)),
    ("tbz with the successors swapped", scalarAccepted bitLoopSource (bitLoopTarget 4 true) bitLoopPoints),
    ("tbnz of the byte register refuses", !scalarAccepted bitLoopSource (bitLoopTarget 5) bitLoopPoints),
    ("tbz of the byte register refuses", !scalarAccepted bitLoopSource (bitLoopTarget 5 true) bitLoopPoints),
    -- The same loop with tokens.
    ("raw byte loop with tokens", tokenAccepted (widened)),
    ("tokens: no extension refuses", !tokenAccepted (widened none)),
    ("tokens: a signed extension refuses", !tokenAccepted (widened (some .sxtb))),
    ("tokens: an edge with other low bits refuses", !tokenAccepted (widened (some .uxtb) 4))]
  let mut failures : UInt32 := 0
  for (name, passed) in controls do
    if !passed then
      IO.eprintln s!"narrow CFG control failed: {name}"
      failures := failures+1
  if failures == 0 then IO.println s!"{controls.length} narrow CFG controls pass"
  return failures

end EvoIR.Core.Symbolic.MachineSelection.NarrowCFGTests
