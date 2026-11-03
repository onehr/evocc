import EvoIR.Machine

/-!
Known bits of the virtual registers of a MIR function. The compiler removes an
extension when the bits above the width are zero (`integer_width.rs`), so a
cutpoint must say how many bits a join register holds. This file repeats those
facts: a `cset` holds one bit, a constant holds its significant bits, a mask or an
unsigned extension cuts the bound, and a join takes the maximum of its incoming
edges.

The result is a guess for the checker, not a fact. The checker tests every edge
against the bound it takes from here. A wrong bound makes a refusal and nothing
else, so nothing in this file is proved or trusted.
-/
namespace EvoIR.Machine.WidthFacts

def regWidth (reg : VReg) : Nat :=
  match reg.class with
  | .gpr32 => 32
  | _ => 64

def significantBits (value : Nat) : Nat :=
  if value = 0 then 0 else Nat.log2 value + 1

def widthMask : Width → Nat
  | .w => 2 ^ 32 - 1
  | .x => 2 ^ 64 - 1

/-- Register identity and the significant bits that it holds. A register that holds
all the bits of its class has no entry. -/
abbrev Known := List (Nat × Nat)

def Known.bound (known : Known) (reg : VReg) : Nat :=
  (known.lookup reg.id).getD (regWidth reg)

inductive Definition where
  | instruction (inst : Instruction)
  | join (arguments : List VReg)

/-- The bits of the destination of an instruction that changes the bound of its
operand. Every other instruction defines a register that holds all its bits. -/
def instructionBits (known : Known) (dst : VReg) : Instruction → Nat
  | .cset .. => 1
  | .movImm _ imm => significantBits imm
  | .mov _ src => known.bound src
  | .binaryImm .and _ lhs imm width =>
    min (known.bound lhs) (significantBits (imm &&& widthMask width))
  | .extend op _ src =>
    if op.signed then (if known.bound src < op.bits then known.bound src else regWidth dst)
    else min (known.bound src) op.bits
  | _ => regWidth dst

def instructionDestination : Instruction → Option VReg
  | .cset dst .. | .movImm dst _ | .mov dst _ | .binaryImm .and dst .. | .extend _ dst _ => some dst
  | _ => none

def terminatorEdges : Terminator → List (Nat × List VReg)
  | .b target args => [(target, args)]
  | .bCond _ _ taken takenArgs untaken untakenArgs => [(taken, takenArgs), (untaken, untakenArgs)]
  | .cb _ _ taken takenArgs untaken untakenArgs => [(taken, takenArgs), (untaken, untakenArgs)]
  | .tb _ _ _ taken takenArgs untaken untakenArgs => [(taken, takenArgs), (untaken, untakenArgs)]
  | .ret _ | .brk _ => []

/-- The registers that the analysis can bound: the destinations above and the
parameters of every block but the entry block. -/
def definitions (f : Function) : List (VReg × Definition) :=
  let edges := f.blocks.flatMap fun block => terminatorEdges block.term
  let instructions := f.blocks.flatMap fun block => block.insts.filterMap fun inst =>
    (instructionDestination inst).map fun dst => (dst, Definition.instruction inst)
  let joins := (f.blocks.drop 1).flatMap fun block =>
    let incoming := (edges.filter fun edge => edge.1 == block.id).map (·.2)
    if incoming.isEmpty then []
    else block.args.zipIdx.filterMap fun (arg, index) =>
      if arg.class == .flags then none
      else some (arg, Definition.join (incoming.filterMap fun arguments => arguments[index]?))
  instructions ++ joins

/-- One sweep. Bounds only decrease. -/
def sweep (defs : List (VReg × Definition)) (known : Known) : Known :=
  defs.foldl (fun known (dst, definition) =>
    let bits := match definition with
      | .join arguments =>
        if arguments.isEmpty then regWidth dst
        else arguments.foldl (fun most reg => max most (known.bound reg)) 0
      | .instruction inst => instructionBits known dst inst
    let bits := min bits (regWidth dst)
    if bits < known.bound dst then (dst.id, bits) :: known.filter (·.1 != dst.id) else known) known

def settle (defs : List (VReg × Definition)) : Nat → Known → Known
  | 0, known => known
  | fuel + 1, known =>
    let next := sweep defs known
    if next == known then known else settle defs fuel next

/-- The bounds of a function. Every sweep that changes a bound lowers one of at most
64 steps of one register, so this many sweeps are enough. -/
def knownBits (f : Function) : Known :=
  let defs := definitions f
  settle defs (64 * defs.length + 1) []

/-- The bound `k` of a cutpoint parameter of IR width `width` held in register `reg`. A bound
at most the width is the register's own. Above the width the register may hold garbage there:
a narrow parameter is then raw (64 bits), and a native one keeps its width. -/
def parameterBound (known : Known) (width : Nat) (reg : VReg) : Nat :=
  let bits := known.bound reg
  if bits ≤ width then max bits 1
  else if width < 32 then 64
  else width

end EvoIR.Machine.WidthFacts
