"""What the Lean receipt pins for the pipeline theorem, and the Lean script that reads it.

`PIPELINE_DEFINITIONS` names the trusted definitions of the AArch64 semantics, the printer, the entry
assumption, the ABI contract and the pipeline check. `PIPELINE_STATEMENTS` gives the statements of
`checkPipeline_sound` and `source_asm_refines`, as Lean prints them. `tools/lean/audit.py` adds both to
its own lists.
"""

PIPELINE_DEFINITIONS = [
    # The target semantics that the pipeline theorem names: the syntax of the AArch64
    # subset, the state, `step`, `execute`, the memory access and `observe`, and what
    # they read outside `EvoIR.Asm`.
    "EvoIR.Machine.Width",
    "EvoIR.Machine.Width.bits",
    "EvoIR.Machine.BinOp",
    "EvoIR.Machine.FlagOp",
    "EvoIR.Machine.WideMul",
    "EvoIR.Machine.ExtOp",
    "EvoIR.Machine.ExtOp.bits",
    "EvoIR.Machine.ExtOp.signed",
    "EvoIR.Machine.Cond",
    "EvoIR.Core.Observation",
    "EvoIR.Core.Source.Fault",
    "EvoIR.Core.Source.IntType.width",
    "EvoIR.Core.Source.IntType.resultBits",
    "EvoIR.Asm.GReg",
    "EvoIR.Asm.Base",
    "EvoIR.Asm.Inst",
    "EvoIR.Asm.Line",
    "EvoIR.Asm.Function",
    "EvoIR.Asm.File",
    "EvoIR.Asm.FrameHint",
    "EvoIR.Asm.Flags",
    "EvoIR.Asm.Flags.holds",
    "EvoIR.Asm.codeBase",
    "EvoIR.Asm.functionSpan",
    "EvoIR.Asm.codeAddress",
    "EvoIR.Asm.decodeAddress",
    "EvoIR.Asm.Control",
    "EvoIR.Asm.State",
    "EvoIR.Asm.update",
    "EvoIR.Asm.view",
    "EvoIR.Asm.State.reg",
    "EvoIR.Asm.State.get",
    "EvoIR.Asm.State.set",
    "EvoIR.Asm.loadBytes",
    "EvoIR.Asm.storeBytes",
    "EvoIR.Asm.widthBytes",
    "EvoIR.Asm.State.inStack",
    "EvoIR.Asm.State.baseValue",
    "EvoIR.Asm.State.load",
    "EvoIR.Asm.State.store",
    "EvoIR.Asm.alu",
    "EvoIR.Asm.addWithCarry",
    "EvoIR.Asm.flagAlu",
    "EvoIR.Asm.logicalFlags",
    "EvoIR.Asm.wideMul",
    "EvoIR.Asm.extend",
    "EvoIR.Asm.bitfield",
    "EvoIR.Asm.insertHalf",
    "EvoIR.Asm.labelIndex",
    "EvoIR.Asm.functionIndex",
    "EvoIR.Asm.returnControl",
    "EvoIR.Asm.State.next",
    "EvoIR.Asm.jump",
    "EvoIR.Asm.execute",
    "EvoIR.Asm.run",
    "EvoIR.Asm.step",
    "EvoIR.Asm.observe",
    # The printer, which `checkPipeline_sound` names in `input.asm.print = input.text`.
    "EvoIR.Asm.File.print",
    "EvoIR.Asm.Function.print",
    "EvoIR.Asm.Line.print",
    "EvoIR.Asm.Inst.print",
    "EvoIR.Asm.GReg.print",
    "EvoIR.Asm.Base.print",
    "EvoIR.Asm.binOpName",
    "EvoIR.Asm.condName",
    "EvoIR.Asm.extOpName",
    "EvoIR.Asm.flagOpName",
    "EvoIR.Asm.wideMulName",
    "EvoIR.Asm.blockLabel",
    "EvoIR.Asm.profileComment",
    "EvoIR.Asm.imm",
    "EvoIR.Asm.offset",
    "EvoIR.Asm.address",
    # The allocated program that `AbiSourceEntry` names, and the stack bound it uses.
    "EvoIR.Alloc.Program",
    "EvoIR.Alloc.Function",
    "EvoIR.Alloc.Block",
    "EvoIR.Alloc.Instruction",
    "EvoIR.Alloc.Terminator",
    "EvoIR.Alloc.Loc",
    "EvoIR.Alloc.Place",
    "EvoIR.Asm.Check.needOf",
    "EvoIR.Asm.Check.stackNeed",
    "EvoIR.Asm.Check.callees",
    "EvoIR.Asm.Check.instructionsOf",
    "EvoIR.Asm.Check.frameBytes",
    # The entry assumption, the contract and the refinement of the pipeline theorem.
    "EvoIR.Asm.Proof.Ctx",
    "EvoIR.Asm.Proof.load64",
    "EvoIR.Asm.Proof.AbiEntry",
    "EvoIR.Asm.Proof.AbiSourceEntry",
    "EvoIR.Asm.Proof.ResultView",
    "EvoIR.Asm.Proof.SourceToAsmRefines",
    "EvoIR.Asm.Proof.AbiContract",
    "EvoIR.Asm.Proof.ReturnsAbi",
    "EvoIR.Pipeline.Input",
    "EvoIR.Pipeline.RewriteStep",
    "EvoIR.Pipeline.selectEntry",
    "EvoIR.Pipeline.entryViewsOk",
    # The relation of the machine arguments of an entry to the source values, which the three
    # statements of ENTRY_STATEMENTS name.
    "EvoIR.Machine.ArgRelated",
    "EvoIR.Machine.ArgsRelated",
    "EvoIR.Pipeline.checkPipeline",
    "EvoIR.Pipeline.refusal",
    # The signature rule of `EvoIR.Core.IR.checkProgram`: a parameter and a result have 1, 8, 16, 32
    # or 64 bits.
    "EvoIR.Core.IR.tokenized",
]

PIPELINE_STATEMENTS = [
    (
        "EvoIR.Pipeline.checkPipeline_sound",
        "∀ {input : EvoIR.Pipeline.Input}, EvoIR.Pipeline.checkPipeline input = true → "
        "input.asm.print = input.text ∧ ∃ f, EvoIR.Pipeline.selectEntry input.source = some f ∧ ∀ "
        "(args : List EvoIR.Core.Source.Value), List.map EvoIR.Core.Source.Value.type args = List.map "
        "(fun x => x.type.type) f.parameters → ∀ (asmEntry : EvoIR.Asm.State) (E : Nat), "
        "EvoIR.Asm.Proof.AbiSourceEntry { p := input.allocated, asm := input.asm, hints := "
        "input.frameHints } f.name args asmEntry E → ∃ sourceEntry, EvoIR.Core.Source.initial "
        "input.source f.symbol args = Except.ok sourceEntry ∧ EvoIR.Asm.Proof.SourceToAsmRefines "
        "input.source input.asm f.returnType.type sourceEntry asmEntry ∧ EvoIR.Asm.Proof.ReturnsAbi "
        "input.asm asmEntry E",
    ),
    (
        "EvoIR.Asm.Proof.source_asm_refines",
        "∀ {source : EvoIR.Core.Source.Program} {ir : EvoIR.Core.IR.Program} {ssa lowered : "
        "EvoIR.Machine.Program} {allocated : EvoIR.Alloc.Program} {allocHints : EvoIR.Alloc.Hints} "
        "{asm : EvoIR.Asm.File} {frameHints : List EvoIR.Asm.FrameHint} {type : "
        "EvoIR.Core.Source.IntType} {sourceEntry : EvoIR.Core.Source.State} {irEntry : "
        "EvoIR.Core.IR.State} {ssaEntry loweredEntry : EvoIR.Machine.State} {name : String} {args : "
        "List EvoIR.Machine.Value}, EvoIR.Core.LoweringRefines source ir type sourceEntry irEntry → "
        "EvoIR.Machine.SelectionRefines ir ssa type irEntry ssaEntry → EvoIR.Machine.TransportRefines "
        "ssa lowered type ssaEntry loweredEntry → EvoIR.Machine.initial lowered name args = Except.ok "
        "loweredEntry → EvoIR.Alloc.checkAllocation lowered allocated allocHints = true → "
        "EvoIR.Asm.Check.checkAsm allocated asm frameHints = true → ∀ (asmEntry : EvoIR.Asm.State) (E "
        ": Nat), EvoIR.Asm.Proof.AbiEntry { p := allocated, asm := asm, hints := frameHints } name "
        "args asmEntry E → EvoIR.Asm.Proof.ResultView allocated name type → "
        "EvoIR.Asm.Proof.SourceToAsmRefines source asm type sourceEntry asmEntry",
    ),
]

# The statements that name `ArgsRelated`: the machine arguments of an entry hold the source values by their
# low bits, and a call instantiates a checked function at the registers that carry its arguments.
ENTRY_STATEMENTS = [
    (
        "EvoIR.Machine.CheckedLowering.checked",
        "∀ {source : EvoIR.Core.IR.Program} {ssa target : EvoIR.Machine.Program} {entry : String} "
        "{parameters : List EvoIR.Core.Source.Parameter} {type : EvoIR.Core.Source.IntType} "
        "(self : EvoIR.Machine.CheckedLowering source ssa target entry parameters type) "
        "(values : List EvoIR.Core.Source.Value) (args : List EvoIR.Machine.Value), "
        "List.map EvoIR.Core.Source.Value.type values = List.map (fun p => p.type.type) parameters → "
        "EvoIR.Machine.ArgsRelated values args → "
        "∃ sourceEntry targetEntry, EvoIR.Core.IR.initial source entry "
        "(EvoIR.Machine.loweringArguments self.tokens values) = Except.ok sourceEntry ∧ "
        "EvoIR.Machine.initial target entry args = Except.ok targetEntry ∧ "
        "EvoIR.Machine.IRToMachineRefines source target type sourceEntry targetEntry",
    ),
    (
        "EvoIR.Core.Symbolic.MachineSelection.TokenSelectionPair.checked",
        "∀ {source : EvoIR.Core.IR.Program} {target : EvoIR.Machine.Program} {entry : String} "
        "{parameters : List EvoIR.Core.Source.Parameter} {type : EvoIR.Core.Source.IntType} "
        "(self : EvoIR.Core.Symbolic.MachineSelection.TokenSelectionPair source target entry parameters type) "
        "(values : List EvoIR.Core.Source.Value) (args : List EvoIR.Machine.Value), "
        "List.map EvoIR.Core.Source.Value.type values = List.map (fun p => p.type.type) parameters → "
        "EvoIR.Machine.ArgsRelated values args → "
        "∃ sourceEntry targetEntry, EvoIR.Core.IR.initial source entry "
        "(List.map EvoIR.Core.Symbolic.sourceValueIR values ++ "
        "[EvoIR.Core.IR.Value.memory { nextId := 1, objects := [] }, EvoIR.Core.IR.Value.world]) = Except.ok sourceEntry ∧ "
        "EvoIR.Machine.initial target entry args = Except.ok targetEntry ∧ "
        "EvoIR.Machine.SelectionRefines source target type sourceEntry targetEntry",
    ),
    (
        "EvoIR.Core.Symbolic.MachineSelection.token_callee_registers",
        "∀ {source : EvoIR.Core.IR.Program} {target : EvoIR.Machine.Program} {name : String} "
        "{type : EvoIR.Core.Source.IntType} "
        "(function : EvoIR.Core.Symbolic.MachineSelection.CheckedTokenFunction source target name type) "
        "(args : List (EvoIR.Core.Symbolic.Word EvoIR.Core.Symbolic.inputWidths)) "
        "(registers : List (EvoIR.Core.Symbolic.MachineSelection.WordExpr EvoIR.Core.Symbolic.inputWidths)), "
        "function.first.widths = List.map Sigma.fst args → "
        "EvoIR.Core.Symbolic.MachineSelection.TokenCalleeRegistersDiagram function args registers",
    ),
]


def definition_text(entry):
    """The text that the receipt digests for one definition of the dump: the whole term.

    The dump prints with every argument, universe level and proof, and adds each auxiliary
    definition that Lean generated for the term. A "⋯" would mean that a part is missing.
    """
    if "⋯" in entry["body"]:
        raise ValueError(f"the dump of {entry['name']} elides a term")
    return entry["body"]


DUMP_TEMPLATE = """\
import Lean
import EvoIR

open Lean Lean.Elab Lean.Elab.Command

private def auditModuleOf (env : Environment) (n : Name) : Name :=
  match env.getModuleIdxFor? n with
  | some idx => env.header.moduleNames[idx.toNat]!
  | none => Name.mkSimple "<current>"

private def auditTargets : List Name := [%(targets)s]

private def auditDefinitions : List Name := [%(definitions)s]

/-- Print with every argument, universe level and proof, and without any elision. -/
private def auditFullOptions (o : Options) : Options :=
  (((o.setBool `pp.all true).setBool `pp.deepTerms true).set `pp.maxSteps (100000000 : Nat)).setBool
    `pp.proofs true

/-- The constants that extend `root`, that the type or the value of `root` uses, and that those
use in turn: what Lean generated for `root` (the function of a recursion, the matchers, the
proofs of a cast). The body of a theorem does not count. -/
private partial def auditAuxiliary (env : Environment) (root : Name) (todo : List Name)
    (seen : NameSet) : NameSet :=
  match todo with
  | [] => seen
  | name :: rest =>
    match env.find? name with
    | none => auditAuxiliary env root rest seen
    | some ci =>
      let value : Array Name := match ci with
        | .thmInfo _ => #[]
        | _ => (ci.value?.map (·.getUsedConstants)).getD #[]
      let fresh := (ci.type.getUsedConstants ++ value).filter
        (fun n => root.isPrefixOf n && n != root && !seen.contains n)
      auditAuxiliary env root (fresh.toList ++ rest) (fresh.foldl (fun set n => set.insert n) seen)

/-- The type and the value of `ci`, printed in full. An inductive type is its constructors: the
names and the types of the fields, in order. A theorem is its statement when `statement` is set:
no proof changes what a definition computes. -/
private def auditConstant (env : Environment) (ci : ConstantInfo) (statement : Bool) :
    MetaM String := withOptions auditFullOptions do
  let ty := toString (← Lean.Meta.ppExpr ci.type)
  let body ← match ci with
    | .inductInfo info => do
        let mut parts : Array String := #[]
        for c in info.ctors do
          match env.find? c with
          | some cc =>
              let fields ← Lean.Meta.forallTelescope cc.type fun xs _ => do
                let mut text := ""
                for x in xs do
                  let decl ← x.fvarId!.getDecl
                  text := text ++ " (" ++ toString decl.userName ++ " : " ++
                    toString (← Lean.Meta.ppExpr decl.type) ++ ")"
                return text
              parts := parts.push (toString c ++ fields)
          | none => pure ()
        pure ("inductive" ++ String.join (parts.toList.map (fun p => " | " ++ p)))
    | .thmInfo _ =>
        if statement then pure "<proof>" else do pure (toString (← Lean.Meta.ppExpr ci.value!))
    | _ =>
      match ci.value? with
      | some v => do pure (toString (← Lean.Meta.ppExpr v))
      | none => pure "<opaque>"
  return ty ++ " := " ++ body

/-- The whole term of a pinned definition: itself, then each auxiliary constant by name. -/
private def auditBody (env : Environment) (d : Name) (ci : ConstantInfo) : MetaM String := do
  let mut text ← auditConstant env ci false
  let auxiliary := (auditAuxiliary env d [d] {}).toArray.qsort (fun a b => a.toString < b.toString)
  for name in auxiliary do
    match env.find? name with
    | some aux => text := text ++ "\\n" ++ toString name ++ " : " ++ (← auditConstant env aux true)
    | none => pure ()
  return text

#eval show CommandElabM Unit from do
  let env ← getEnv
  let mut axioms : Array Json := #[]
  for (n, ci) in env.constants.toList do
    match ci with
    | .axiomInfo ax =>
        let ty ← liftTermElabM (do return toString (← Lean.Meta.ppExpr ax.type))
        axioms := axioms.push (Json.mkObj
          [("name", toString n), ("module", toString (auditModuleOf env n)), ("type", ty)])
    | _ => pure ()
  let mut targets : Array Json := #[]
  for t in auditTargets do
    match env.find? t with
    | none => targets := targets.push (Json.mkObj [("name", toString t), ("missing", true)])
    | some ci =>
        let ty ← liftTermElabM (do return toString (← Lean.Meta.ppExpr ci.type))
        let deps ← liftTermElabM (Lean.collectAxioms t)
        targets := targets.push (Json.mkObj
          [("name", toString t), ("type", ty),
           ("axioms", Json.arr (deps.map (fun d => Json.str (toString d))))])
  let mut defs : Array Json := #[]
  for d in auditDefinitions do
    match env.find? d with
    | none => defs := defs.push (Json.mkObj [("name", toString d), ("missing", true)])
    | some ci =>
        -- the type for a reader, as the default printer shows it; the body for the digest
        let ty ← liftTermElabM (do return toString (← Lean.Meta.ppExpr ci.type))
        let body ← liftTermElabM (auditBody env d ci)
        defs := defs.push (Json.mkObj
          [("name", toString d), ("type", ty), ("body", body)])
  -- every theorem the audited modules declare, so an unused sorry cannot hide
  let mut sorried : Array Json := #[]
  for (n, ci) in env.constants.toList do
    if (`EvoIR).isPrefixOf n && !n.isInternal then
      match ci with
      | .thmInfo _ =>
          let deps ← liftTermElabM (Lean.collectAxioms n)
          if deps.contains ``sorryAx then
            sorried := sorried.push (Json.str (toString n))
      | _ => pure ()
  let out := Json.mkObj
    [("lean_version", Json.str Lean.versionString),
     ("axioms", Json.arr axioms),
     ("targets", Json.arr targets),
     ("definitions", Json.arr defs),
     ("sorried", Json.arr sorried),
     ("registry", Json.arr ((EvoIR.registry.map (fun r => Json.str r.render)).toArray)),
     ("guard_registry", Json.arr ((EvoIR.Guards.registry.map (fun r => Json.str r.render)).toArray))]
  IO.println "===AUDIT-JSON==="
  IO.println out.compress
"""
