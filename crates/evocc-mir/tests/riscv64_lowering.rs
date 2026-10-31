//! RISC-V64 lowering, allocation and refusals (`docs/design/riscv64-linux.md`,
//! Sections 3.3 and 6): integer pieces take `a0` to `a7` in order and then
//! 8-byte stack slots, a `bits<128>` takes two consecutive positions without
//! even-register rounding, results take `a0` and `a1`, a 32-bit value crosses
//! every boundary sign-extended to 64 bits, and every form outside M1 is
//! refused by name before allocation.

use std::collections::{BTreeMap, BTreeSet};

use evocc_evoir::{parse_section9_module, Module};
use evocc_mir::emit::CodegenOptions;
use evocc_mir::regalloc::{checked_out_of_ssa, is_scratch};
use evocc_mir::{
    allocate_for, compile_module_for, compile_module_with_options, inst_defs, inst_uses,
    lower_module_for, term_uses, verify_allocation_for, ExtOp, MFunction, MInst, MTerm, NativeStop,
    RegClass, RelocationModel, Target,
};

const RISCV64: Target = Target::LinuxRiscv64;
const EFFECTS_NONE: &str = "effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }";
const EFFECTS_ALL: &str = "effects { reads={all}, writes={all}, volatile=true, atomic=true, io=true, fenv=true, may_trap=true, may_unwind=true }";

fn module(text: &str) -> Module {
    let text = text
        .replace("EFFECTS_NONE", EFFECTS_NONE)
        .replace("EFFECTS_ALL", EFFECTS_ALL);
    parse_section9_module(text.as_bytes()).unwrap_or_else(|error| panic!("{error}\n{text}"))
}

/// Seven integer arguments, a `bits<128>` and one more integer; a function
/// that calls it and an external callee with narrow arguments; an indirect
/// call; and a pair after a 32-bit argument.
const CALLS: &str = "\
declare @ext(bits<8> sext, bits<16>, bits<32>, mem<all>, world) -> (bits<32>, mem<all>, world) cc = target_default

func @many(%arg0: bits<64>, %arg1: bits<64>, %arg2: bits<64>, %arg3: bits<64>, %arg4: bits<64>, %arg5: bits<64>, %arg6: bits<64>, %arg7: bits<128>, %arg8: bits<64>, %arg9: mem<all>, %arg10: world) -> (bits<64>, mem<all>, world) cc = target_default
    EFFECTS_NONE
{
^entry(%v0: bits<64>, %v1: bits<64>, %v2: bits<64>, %v3: bits<64>, %v4: bits<64>, %v5: bits<64>, %v6: bits<64>, %v7: bits<128>, %v8: bits<64>, %v9: mem<all>, %v10: world):
    %v11 = trunc.bits<64> %v7
    %v12 = add.bits<64> %v0, %v11
    %v13 = add.bits<64> %v12, %v8
    ret %v13, %v9, %v10
}

func @caller(%arg0: bits<32>, %arg1: mem<all>, %arg2: world) -> (bits<32>, mem<all>, world) cc = target_default
    EFFECTS_ALL
{
^entry(%v0: bits<32>, %v1: mem<all>, %v2: world):
    %v3 = trunc.bits<8> %v0
    %v4 = trunc.bits<16> %v0
    (%v5, %v6, %v7) = call @ext(%v3, %v4, %v0, %v1, %v2)
    %v8 = sext.bits<64> %v0
    %v9 = sext.bits<128> %v0
    (%v10, %v11, %v12) = call @many(%v8, %v8, %v8, %v8, %v8, %v8, %v8, %v9, %v8, %v6, %v7)
    %v13 = trunc.bits<32> %v10
    %v14 = add.bits<32> %v5, %v13
    ret %v14, %v11, %v12
}

func @indirect(%arg0: fnptr<(bits<8> sext, bits<16>, bits<32>, mem<all>, world)->(bits<32>, mem<all>, world)>, %arg1: bits<32>, %arg2: mem<all>, %arg3: world) -> (bits<32>, mem<all>, world) cc = target_default
    EFFECTS_ALL
{
^entry(%v0: fnptr<(bits<8> sext, bits<16>, bits<32>, mem<all>, world)->(bits<32>, mem<all>, world)>, %v1: bits<32>, %v2: mem<all>, %v3: world):
    %v4 = trunc.bits<8> %v1
    %v5 = trunc.bits<16> %v1
    (%v6, %v7, %v8) = call %v0(%v4, %v5, %v1, %v2, %v3)
    ret %v6, %v7, %v8
}

func @pair(%arg0: bits<32>, %arg1: bits<128>, %arg2: mem<all>, %arg3: world) -> (bits<128>, mem<all>, world) cc = target_default
    EFFECTS_NONE
{
^entry(%v0: bits<32>, %v1: bits<128>, %v2: mem<all>, %v3: world):
    %v4 = sext.bits<128> %v0
    %v5 = add.bits<128> %v1, %v4
    ret %v5, %v2, %v3
}
";

/// Nine integer arguments fill `a0` to `a7` and one stack slot, so the
/// following `bits<128>` starts at the next 16-byte-aligned slot.
const LATE_PAIR: &str = "\
func @late(%arg0: bits<64>, %arg1: bits<64>, %arg2: bits<64>, %arg3: bits<64>, %arg4: bits<64>, %arg5: bits<64>, %arg6: bits<64>, %arg7: bits<64>, %arg8: bits<64>, %arg9: bits<128>, %arg10: mem<all>, %arg11: world) -> (bits<128>, mem<all>, world) cc = target_default
    EFFECTS_NONE
{
^entry(%v0: bits<64>, %v1: bits<64>, %v2: bits<64>, %v3: bits<64>, %v4: bits<64>, %v5: bits<64>, %v6: bits<64>, %v7: bits<64>, %v8: bits<64>, %v9: bits<128>, %v10: mem<all>, %v11: world):
    ret %v9, %v10, %v11
}

func @call_late(%arg0: bits<64>, %arg1: mem<all>, %arg2: world) -> (bits<128>, mem<all>, world) cc = target_default
    EFFECTS_NONE
{
^entry(%v0: bits<64>, %v1: mem<all>, %v2: world):
    %v3 = sext.bits<128> %v0
    (%v4, %v5, %v6) = call @late(%v0, %v0, %v0, %v0, %v0, %v0, %v0, %v0, %v0, %v3, %v1, %v2)
    ret %v4, %v5, %v6
}
";

fn function<'a>(functions: &'a [MFunction], name: &str) -> &'a MFunction {
    functions
        .iter()
        .find(|function| function.name == name)
        .unwrap_or_else(|| panic!("no @{name}"))
}

fn insts(function: &MFunction) -> impl Iterator<Item = &MInst> {
    function.blocks.iter().flat_map(|block| &block.insts)
}

fn call_arguments(function: &MFunction) -> Vec<usize> {
    insts(function)
        .filter_map(|inst| match inst {
            MInst::Bl { args, .. } | MInst::Blr { args, .. } => Some(args.len()),
            _ => None,
        })
        .collect()
}

#[test]
fn integer_pieces_take_consecutive_positions_without_pair_rounding() {
    let module = module(CALLS);
    let lowered = lower_module_for(RISCV64, &module, &|name| name == "ext").expect("M1 forms");
    // The 32-bit argument, then the two halves of the pair: no filler.
    assert_eq!(function(&lowered.functions, "pair").blocks[0].args.len(), 3);
    assert_eq!(
        function(&lowered.functions, "many").blocks[0].args.len(),
        10
    );
    assert_eq!(
        call_arguments(function(&lowered.functions, "caller")),
        [3, 10]
    );
    // AArch64 Linux rounds the pair to an even register: the control case.
    let aarch64 = lower_module_for(Target::Linux, &module, &|name| name == "ext").unwrap();
    assert_eq!(function(&aarch64.functions, "pair").blocks[0].args.len(), 4);
}

#[test]
fn a_pair_on_the_stack_starts_at_an_even_slot() {
    let module = module(LATE_PAIR);
    let lowered = lower_module_for(RISCV64, &module, &|_| false).unwrap();
    // Eight registers, one slot, one filler slot and the two halves.
    assert_eq!(
        function(&lowered.functions, "late").blocks[0].args.len(),
        12
    );
    assert_eq!(
        call_arguments(function(&lowered.functions, "call_late")),
        [12]
    );
    let slots = allocated_slots(&lowered.functions);
    assert_eq!(slots["late"].0, BTreeSet::from([0, 1, 2, 3]));
    assert_eq!(slots["call_late"].1, BTreeSet::from([0, 1, 2, 3]));
    assert_eq!(slots["call_late"].2, 32);
}

fn extensions(function: &MFunction) -> BTreeSet<ExtOp> {
    insts(function)
        .filter_map(|inst| match inst {
            MInst::Extend { op, .. } => Some(*op),
            _ => None,
        })
        .collect()
}

#[test]
fn narrow_arguments_are_extended_by_their_marks_and_words_by_their_sign() {
    let module = module(CALLS);
    let lowered = lower_module_for(RISCV64, &module, &|name| name == "ext").unwrap();
    // The signed byte by its sign, the unsigned halfword by zeros and the
    // word by its sign, for the direct call and for the indirect one.
    for name in ["caller", "indirect"] {
        let found = extensions(function(&lowered.functions, name));
        for op in [ExtOp::Sxtb, ExtOp::Uxth, ExtOp::Sxtw] {
            assert!(found.contains(&op), "{name}: {op:?} not in {found:?}");
        }
    }
}

/// Every register at an ABI boundary of `function`: its entry arguments, the
/// arguments and results of its calls and the values it returns.
fn boundary_registers(function: &MFunction) -> Vec<evocc_mir::VReg> {
    let mut registers = function.blocks[0].args.clone();
    for block in &function.blocks {
        for inst in &block.insts {
            if let MInst::Bl { args, results, .. } | MInst::Blr { args, results, .. } = inst {
                registers.extend(args.iter().chain(results));
            }
        }
        if let MTerm::Ret { values } = &block.term {
            registers.extend(values);
        }
    }
    registers
}

#[test]
fn every_boundary_value_is_a_64_bit_register() {
    let module = module(CALLS);
    let lowered = lower_module_for(RISCV64, &module, &|name| name == "ext").unwrap();
    for function in &lowered.functions {
        let registers = boundary_registers(function);
        assert!(!registers.is_empty(), "@{}", function.name);
        for register in registers {
            assert_eq!(register.class, RegClass::Gpr64, "@{}", function.name);
        }
    }
    // A 32-bit result leaves through `sext.w`.
    let caller = function(&lowered.functions, "caller");
    let returned = match &caller.blocks.last().unwrap().term {
        MTerm::Ret { values } => values[0],
        other => panic!("{other:?}"),
    };
    assert!(insts(caller).any(|inst| matches!(
        inst,
        MInst::Extend { op: ExtOp::Sxtw, dst, .. } if *dst == returned
    )));
}

type Slots = (BTreeSet<u32>, BTreeSet<u32>, u64);

/// The incoming slots, the outgoing slots and the outgoing area of each
/// function after allocation, which the RISC-V64 verifier accepts.
fn allocated_slots(functions: &[MFunction]) -> BTreeMap<String, Slots> {
    let mut found = BTreeMap::new();
    for function in functions {
        let destroyed = checked_out_of_ssa(function, true).expect("valid EvoMIR");
        let allocated = allocate_for(RISCV64, &destroyed).expect("allocation");
        verify_allocation_for(RISCV64, &allocated)
            .unwrap_or_else(|refusal| panic!("@{}: {refusal:?}", function.name));
        let mut incoming = BTreeSet::new();
        let mut outgoing = BTreeSet::new();
        let mut registers = BTreeMap::new();
        for block in &allocated.blocks {
            for inst in &block.insts {
                match inst {
                    MInst::IncomingArg { slot, .. } => {
                        incoming.insert(*slot);
                    }
                    MInst::OutgoingArg { slot, .. } => {
                        outgoing.insert(*slot);
                    }
                    _ => {}
                }
                for reg in inst_defs(inst).into_iter().chain(inst_uses(inst)) {
                    registers.insert(reg.id, reg);
                }
            }
            for reg in term_uses(&block.term) {
                registers.insert(reg.id, reg);
            }
        }
        // No value takes a reserved register: zero, ra, sp, gp, tp, t0 to t3
        // and s0. Only the cycle scratch takes t3, and flags carry a tag.
        for (id, number) in &allocated.assignment {
            let Some(reg) = registers.get(id) else {
                continue;
            };
            if reg.class == RegClass::Flags || is_scratch(*reg) {
                continue;
            }
            assert!(
                !matches!(number, 0..=8 | 28),
                "@{} {reg} in register {number}",
                function.name
            );
        }
        found.insert(
            function.name.clone(),
            (incoming, outgoing, allocated.outgoing),
        );
    }
    found
}

#[test]
fn stack_pieces_follow_the_lp64d_registers_after_allocation() {
    let module = module(CALLS);
    let lowered = lower_module_for(RISCV64, &module, &|name| name == "ext").unwrap();
    let slots = allocated_slots(&lowered.functions);
    // The high half of the pair and the last integer arrive on the stack.
    assert_eq!(slots["many"].0, BTreeSet::from([0, 1]));
    assert_eq!(slots["caller"].1, BTreeSet::from([0, 1]));
    assert_eq!(slots["caller"].2, 16);
    assert!(slots["pair"].0.is_empty() && slots["indirect"].1.is_empty());
}

fn refusals(text: &str) -> Vec<(String, String)> {
    let module = module(text);
    lower_module_for(RISCV64, &module, &|_| false)
        .expect_err("outside the scope")
        .into_iter()
        .map(|refusal| (refusal.code.to_owned(), refusal.detail))
        .collect()
}

/// Whether the RISC-V64 lowering accepts `text`.
fn lowers(text: &str) -> bool {
    lower_module_for(RISCV64, &module(text), &|_| false).is_ok()
}

fn assert_refused(text: &str, code: &str, subject: &str) {
    let found = refusals(text);
    assert!(
        found.iter().any(|(found, detail)| found == code
            && detail.contains(subject)
            && detail.contains("outside the RISC-V64 scope")),
        "expected {code} naming {subject}: {found:?}"
    );
}

const THREE_RESULTS: &str = "\
func @three(%arg0: bits<32>, %arg1: mem<all>, %arg2: world) -> (bits<32>, bits<32>, bits<32>, mem<all>, world) cc = target_default
    EFFECTS_NONE
{
^entry(%v0: bits<32>, %v1: mem<all>, %v2: world):
    ret %v0, %v0, %v0, %v1, %v2
}
";

/// Two values that need three result registers.
const PAIR_AND_WORD: &str = "\
func @both(%arg0: bits<128>, %arg1: bits<32>, %arg2: mem<all>, %arg3: world) -> (bits<128>, bits<32>, mem<all>, world) cc = target_default
    EFFECTS_NONE
{
^entry(%v0: bits<128>, %v1: bits<32>, %v2: mem<all>, %v3: world):
    ret %v0, %v1, %v2, %v3
}
";

/// Nine values that need nine result registers.
fn nine_results() -> String {
    let types = ["bits<32>"; 9].join(", ");
    let values = ["%v0"; 9].join(", ");
    format!(
        "func @nine(%arg0: bits<32>, %arg1: mem<all>, %arg2: world) -> ({types}, mem<all>, world) cc = target_default\n    EFFECTS_NONE\n{{\n^entry(%v0: bits<32>, %v1: mem<all>, %v2: world):\n    ret {values}, %v1, %v2\n}}\n"
    )
}

/// Compiler-internal functions return up to eight values in `a0` to `a7`; C
/// signatures need only two, so the convention for the others does not meet
/// GCC. More than eight are refused.
#[test]
fn up_to_eight_result_registers_are_admitted_and_more_are_refused() {
    for text in [THREE_RESULTS, PAIR_AND_WORD] {
        assert!(lowers(text), "{text}");
        assert!(lower_module_for(Target::Linux, &module(text), &|_| false).is_ok());
    }
    let text = nine_results();
    let found = refusals(&text);
    assert!(found.iter().any(|(code, _)| code == "E4013"), "{found:?}");
}

const FLOATING: &str = "\
func @twice(%arg0: f64, %arg1: mem<all>, %arg2: world) -> (f64, mem<all>, world) cc = target_default
    EFFECTS_NONE
{
^entry(%v0: f64, %v1: mem<all>, %v2: world):
    %v3 = fp.add %v0, %v0 : f64
    ret %v3, %v1, %v2
}
";

const BINARY128: &str = "\
func @twice(%arg0: f128, %arg1: mem<all>, %arg2: world) -> (f128, mem<all>, world) cc = target_default
    EFFECTS_NONE
{
^entry(%v0: f128, %v1: mem<all>, %v2: world):
    %v3 = fp.add %v0, %v0 : f128
    ret %v3, %v1, %v2
}
";

const HALF: &str = "\
func @widen(%arg0: f16, %arg1: mem<all>, %arg2: world) -> (f32, mem<all>, world) cc = target_default
    EFFECTS_NONE
{
^entry(%v0: f16, %v1: mem<all>, %v2: world):
    %v3 = fp.convert %v0 : f32
    ret %v3, %v1, %v2
}
";

const COMPLEX_PRODUCT: &str = "\
func @product(%arg0: f64, %arg1: f64, %arg2: f64, %arg3: f64, %arg4: mem<all>, %arg5: world) -> (f64, mem<all>, world) cc = target_default
    EFFECTS_NONE
{
^entry(%v0: f64, %v1: f64, %v2: f64, %v3: f64, %v4: mem<all>, %v5: world):
    %v6 = fp.cmul.real %v0, %v1, %v2, %v3 : f64
    ret %v6, %v4, %v5
}
";

/// A binary128 product: libgcc's `__multc3` returns through memory.
const COMPLEX_QUAD_PRODUCT: &str = "\
func @product(%arg0: f128, %arg1: f128, %arg2: f128, %arg3: f128, %arg4: mem<all>, %arg5: world) -> (f128, mem<all>, world) cc = target_default
    EFFECTS_NONE
{
^entry(%v0: f128, %v1: f128, %v2: f128, %v3: f128, %v4: mem<all>, %v5: world):
    %v6 = fp.cmul.real %v0, %v1, %v2, %v3 : f128
    ret %v6, %v4, %v5
}
";

const VARIADIC: &str = "\
func @first(%arg0: bits<32>, ..., %arg1: mem<all>, %arg2: world) -> (bits<32>, mem<all>, world) cc = target_default
    EFFECTS_NONE
{
^entry(%v0: bits<32>, %v1: mem<all>, %v2: world):
    ret %v0, %v1, %v2
}
";

/// A record that LP64D may pass in a floating-point register.
const FLOATING_RECORD: &str = "\
func @take(%arg0: ptr<generic> byval(16, 8, hfa=2xf64), %arg1: mem<all>, %arg2: world) -> (bits<32>, mem<all>, world) cc = target_default
    EFFECTS_NONE
{
^entry(%v0: ptr<generic>, %v1: mem<all>, %v2: world):
    %v3 = const.bits<32> 0
    ret %v3, %v1, %v2
}
";

/// A record that LP64D passes in `fa0` and `a0`.
const LP64D_RECORD: &str = "\
func @take(%arg0: ptr<generic> byval(16, 8, lp64d=f64@0+i64@8), %arg1: mem<all>, %arg2: world) -> (bits<32>, mem<all>, world) cc = target_default
    EFFECTS_NONE
{
^entry(%v0: ptr<generic>, %v1: mem<all>, %v2: world):
    %v3 = const.bits<32> 0
    ret %v3, %v1, %v2
}
";

/// Integer records: one word, two words, an aligned pair and a record
/// result that goes through the hidden pointer.
const RECORDS: &str = "\
func @take(%arg0: ptr<generic> byval(8, 8), %arg1: ptr<generic> byval(24, 8), %arg2: ptr<generic> byval(16, 16), %arg3: ptr<generic> sret(24, 8), %arg4: mem<all>, %arg5: world) -> (bits<32>, mem<all>, world) cc = target_default
    EFFECTS_NONE
{
^entry(%v0: ptr<generic>, %v1: ptr<generic>, %v2: ptr<generic>, %v3: ptr<generic>, %v4: mem<all>, %v5: world):
    %v6 = const.bits<32> 0
    ret %v6, %v4, %v5
}
";

const GLOBAL: &str = "\
global @counter origin=0 kind=file visibility=external size=4 align=4 bytes=00000000 initialized=1111

func @read(%arg0: mem<all>, %arg1: world) -> (bits<32>, mem<all>, world) cc = target_default
    EFFECTS_NONE
{
^entry(%v0: mem<all>, %v1: world):
    %v2 = const.bits<32> 0
    ret %v2, %v0, %v1
}
";

const LEAF: &str = "\
func @leaf(%arg0: bits<32>, %arg1: mem<all>, %arg2: world) -> (bits<32>, mem<all>, world) cc = target_default
    EFFECTS_NONE
{
^entry(%v0: bits<32>, %v1: mem<all>, %v2: world):
    ret %v0, %v1, %v2
}
";

/// A binary64 complex product is a call of libgcc's `__muldc3`.
#[test]
fn a_double_complex_product_lowers_to_a_helper_call() {
    let lowered = lower_module_for(RISCV64, &module(COMPLEX_PRODUCT), &|_| false)
        .expect("a double complex product lowers");
    assert!(format!("{:?}", lowered.functions).contains("__muldc3"));
}

#[test]
fn forms_outside_the_scope_are_refused_by_name() {
    assert_refused(HALF, "E4009", "half-precision floating point");
    assert_refused(
        COMPLEX_QUAD_PRODUCT,
        "E4009",
        "complex long double multiplication and division",
    );
    assert_refused(FLOATING_RECORD, "E4009", "records with floating-point");
    let patchable = LEAF.replacen("target_default", "target_default patchable_entry=2,0", 1);
    assert_refused(&patchable, "E4009", "patchable function entry");
    // The same functions lower for AArch64 Linux.
    for text in [HALF, FLOATING_RECORD, &patchable] {
        assert!(lower_module_for(Target::Linux, &module(text), &|_| false).is_ok());
    }
}

/// Binary32, binary64 and binary128 scalars, the records that LP64D passes
/// by their pieces and a variadic function are inside M3.
#[test]
fn floating_point_piece_records_and_varargs_are_admitted() {
    for text in [FLOATING, BINARY128, LP64D_RECORD, VARIADIC] {
        assert!(lowers(text), "{text}");
        assert_eq!(
            outside_scope(text, &CodegenOptions::default()),
            Vec::<String>::new()
        );
    }
}

const BINARY128_FMA: &str = "\
func @fused(%arg0: f128, %arg1: f128, %arg2: f128, %arg3: mem<all>, %arg4: world) -> (f128, mem<all>, world) cc = target_default
    EFFECTS_NONE
{
^entry(%v0: f128, %v1: f128, %v2: f128, %v3: mem<all>, %v4: world):
    %v5 = fp.fma %v0, %v1, %v2 : f128
    ret %v5, %v3, %v4
}
";

/// No register holds a binary128 value: it is two general registers, and an
/// operation on it is a call of the libgcc helper that the target measures.
#[test]
fn binary128_is_a_pair_of_general_registers_and_a_helper_call() {
    for (text, helper) in [(BINARY128, "__addtf3"), (BINARY128_FMA, "fmal")] {
        let assembly = compile_module_for(RISCV64, &module(text), &|_| true).unwrap();
        assert!(assembly.contains(&format!("call {helper}")), "{assembly}");
        // The register operands of every instruction are general registers.
        for operand in ["fa0", "fa1", "ft0", "ft10", "fs0"] {
            assert!(!assembly.contains(operand), "{operand} in\n{assembly}");
        }
    }
    // The same module keeps its vector register on AArch64 Linux.
    let aarch64 = compile_module_for(Target::Linux, &module(BINARY128), &|_| true).unwrap();
    assert!(
        aarch64.contains("bl __addtf3") && aarch64.contains("v0.16b"),
        "{aarch64}"
    );
}

/// The interpreter runs the helper call of a lowered binary128 operation on
/// the pairs of the integer convention, with the model of RISC-V64.
#[test]
fn the_interpreter_runs_binary128_helpers_on_pairs_of_integers() {
    use evocc_mir::{interp::interpret_module_with_target, MirLimits, MirValue};
    let machine = lower_module_for(RISCV64, &module(BINARY128), &|_| false).unwrap();
    let target = evocc_types::TargetDataLayout::riscv64_unknown_linux_gnu();
    let run = |bits: u128| {
        let arguments = [
            MirValue::Int(bits as u64),
            MirValue::Int((bits >> 64) as u64),
        ];
        interpret_module_with_target(
            &machine,
            "twice",
            &arguments,
            &target,
            MirLimits::new(1_000),
        )
        .unwrap()
        .results
    };
    let one = 0x3fff_0000_0000_0000_0000_0000_0000_0000;
    let quiet = 0x7fff_8000_0000_0000_0000_0000_0000_0123;
    assert_eq!(
        run(one),
        vec![MirValue::Int(0), MirValue::Int(0x4000_0000_0000_0000)]
    );
    // libgcc's __addtf3 returns the quiet NaN without payload.
    assert_eq!(
        run(quiet),
        vec![MirValue::Int(0), MirValue::Int(0x7fff_8000_0000_0000)]
    );
}

/// Globals, integer records and the stack protector are inside M3.
#[test]
fn globals_integer_records_and_the_stack_protector_are_admitted() {
    let protected = LEAF.replacen("target_default", "target_default stack_protect", 1);
    for text in [GLOBAL, RECORDS, &protected] {
        assert_eq!(
            outside_scope(text, &CodegenOptions::default()),
            Vec::<String>::new()
        );
        assert!(lowers(text), "{text}");
    }
}

/// The details of the refusals that name a form outside M3; none when the
/// native path emits the module.
fn outside_scope(text: &str, options: &CodegenOptions) -> Vec<String> {
    match compile_module_with_options(
        RISCV64,
        &module(text),
        &|_| true,
        RelocationModel::PositionIndependent,
        options,
    ) {
        Ok(_) => Vec::new(),
        Err(NativeStop::Lowering(refusals)) => refusals
            .into_iter()
            .map(|refusal| refusal.detail)
            .filter(|detail| detail.contains("outside the RISC-V64 scope"))
            .collect(),
        Err(other) => panic!("expected a named refusal: {other:?}"),
    }
}

fn compile_refusals(options: &CodegenOptions) -> Vec<String> {
    outside_scope(LEAF, options)
}

/// A word in a 4-byte-aligned frame slot and a word at offset 1 of a packed
/// record, as the C front end writes them.
const FRAME_WORDS: &str = "\
func @slot(%arg0: bits<32>, %arg1: mem<all>, %arg2: world) -> (bits<32>, mem<all>, world) cc = target_default
    effects { reads={all}, writes={all}, volatile=false, atomic=false, io=false, fenv=false, may_trap=true, may_unwind=false }
{
^entry(%v0: bits<32>, %v1: mem<all>, %v2: world):
    (%v3, %v4, %v5) = alloca %v1, %v2 [origin=3, size=8, align=4]
    %v6 = const.bits<32> 1
    %v7 = and.bits<32> %v0, %v6
    %v8 = ptr.offset.add.signed %v3, %v7 [scale=4]
    %v9 = pointer_valid %v4, %v8
    %v10 = access_in_bounds %v9, %v8 [size=4, align=4]
    (%v11, %v12) = store %v10, %v5, %v8, %v0
    %v13 = const.bits<32> 0
    %v14 = ptr.offset.add.signed %v3, %v13 [scale=4]
    %v15 = pointer_valid %v11, %v14
    %v16 = access_in_bounds %v15, %v14 [size=4, align=4]
    (%v17, %v18, %v19) = load %v16, %v12, %v14 : bits<32>
    ret %v17, %v18, %v19
}
";

const PACKED_WORD: &str = "\
func @get(%arg0: bits<32>, %arg1: mem<all>, %arg2: world) -> (bits<32>, mem<all>, world) cc = target_default
    effects { reads={all}, writes={all}, volatile=false, atomic=false, io=false, fenv=false, may_trap=true, may_unwind=false }
{
^entry(%v0: bits<32>, %v1: mem<all>, %v2: world):
    (%v3, %v4, %v5) = alloca %v1, %v2 [origin=1, size=5, align=1]
    %v6 = const.bits<64> 1
    %v7 = ptr.offset.add.unsigned %v3, %v6 [scale=1]
    %v8 = pointer_valid %v4, %v7
    %v9 = access_in_bounds %v8, %v7 [size=4, align=1]
    (%v10, %v11) = store %v9, %v5, %v7, %v0
    %v12 = const.bits<64> 1
    %v13 = ptr.offset.add.unsigned %v3, %v12 [scale=1]
    %v14 = pointer_valid %v10, %v13
    %v15 = access_in_bounds %v14, %v13 [size=4, align=1]
    (%v16, %v17, %v18) = load %v15, %v11, %v13 : bits<32>
    ret %v16, %v17, %v18
}
";

#[test]
fn frame_accesses_are_admitted_at_every_alignment() {
    let options = CodegenOptions::default();
    for text in [FRAME_WORDS, CALLS, PACKED_WORD] {
        assert_eq!(outside_scope(text, &options), Vec::<String>::new());
    }
}

#[test]
fn code_generation_options_outside_the_scope_are_refused_by_name() {
    type Setting = fn(&mut CodegenOptions);
    let cases: [(&str, Setting); 8] = [
        ("function sections", |o| o.function_sections = true),
        ("data sections", |o| o.data_sections = true),
        ("unwind tables", |o| o.unwind_tables = true),
        ("AArch64 code-generation option", |o| {
            o.general_registers_only = true
        }),
        ("AArch64 code-generation option", |o| o.sign_returns = true),
        ("AArch64 code-generation option", |o| {
            o.strict_alignment = true
        }),
        ("AArch64 code-generation option", |o| {
            o.compact_constants = true
        }),
        ("AArch64 code-generation option", |o| {
            o.frame.paired_saves = true
        }),
    ];
    for (subject, setting) in cases {
        let mut options = CodegenOptions::default();
        setting(&mut options);
        let details = compile_refusals(&options);
        assert!(
            details
                .iter()
                .any(|detail| detail.contains(subject)
                    && detail.contains("outside the RISC-V64 scope")),
            "{subject}: {details:?}"
        );
    }
}

#[test]
fn an_admitted_function_has_only_general_registers() {
    let module = module(CALLS);
    let lowered = lower_module_for(RISCV64, &module, &|name| name == "ext").unwrap();
    for function in &lowered.functions {
        for block in &function.blocks {
            for reg in block
                .args
                .iter()
                .copied()
                .chain(block.insts.iter().flat_map(inst_defs))
                .chain(block.insts.iter().flat_map(inst_uses))
            {
                assert!(!reg.class.is_simd(), "@{}: {reg}", function.name);
            }
        }
    }
}

/// The verifier rejects what the allocator never produces: a value that lives
/// across a call in a caller-saved register, in a register that an expansion
/// writes or in the register of another live value.
#[test]
fn the_verifier_rejects_clobbers_scratch_registers_and_overlaps() {
    let module = module(CALLS);
    let lowered = lower_module_for(RISCV64, &module, &|name| name == "ext").unwrap();
    let caller = function(&lowered.functions, "caller");
    let destroyed = checked_out_of_ssa(caller, true).expect("valid EvoMIR");
    let allocated = allocate_for(RISCV64, &destroyed).expect("allocation");
    verify_allocation_for(RISCV64, &allocated).expect("the allocation itself is valid");
    // s1 and s2 to s11 hold what lives across a call.
    let callee_saved = [9_u8, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27];
    let held: Vec<(u32, u8)> = allocated
        .assignment
        .iter()
        .filter(|(_, number)| callee_saved.contains(number))
        .map(|(id, number)| (*id, *number))
        .collect();
    assert!(!held.is_empty(), "@caller keeps a value across a call");
    for (id, _) in &held {
        // t6 is caller-saved and free; t0 and t1 are the expansion scratch,
        // and t2 holds the software flags.
        for (register, why) in [
            (31, "clobbered by the call"),
            (5, "t0"),
            (6, "t1"),
            (7, "t2"),
        ] {
            let mut wrong = allocated.clone();
            wrong.assignment.insert(*id, register);
            assert!(
                verify_allocation_for(RISCV64, &wrong).is_err(),
                "v{id} in x{register} ({why}) was accepted"
            );
        }
    }
    // Two values that live at once cannot share a register.
    if let [(first, _), (second, number), ..] = held[..] {
        let mut wrong = allocated.clone();
        wrong.assignment.insert(first, number);
        assert!(
            verify_allocation_for(RISCV64, &wrong).is_err(),
            "v{first} and v{second} in x{number} were accepted"
        );
    }
}
