use evocc_mir::generic::abi::AbiFacts;
use evocc_mir::generic::allocation::{
    allocate, allocate_with_options, AllocationOptions, AllocationTarget,
};
use evocc_mir::generic::allocverify::verify_allocation;
use evocc_mir::generic::machine::MachInst;
use evocc_mir::generic::register::RegisterBank;
use evocc_mir::isa::aarch64::allocation::Aarch64Allocation;
use evocc_mir::{BinOp, MBlock, MFunction, MInst, MTerm, RegClass, Target, VReg, Width};

struct ClobberingTarget {
    inner: Aarch64Allocation,
    clobbers: &'static [u8],
}

impl ClobberingTarget {
    fn new(clobbers: &'static [u8]) -> Self {
        Self {
            inner: Aarch64Allocation::for_target(Target::Linux),
            clobbers,
        }
    }
}

impl AllocationTarget<RegClass, MInst> for ClobberingTarget {
    fn bank(&self, class: RegClass) -> RegisterBank {
        self.inner.bank(class)
    }
    fn candidates(&self, class: RegClass, across_call: bool) -> &'static [u8] {
        self.inner.candidates(class, across_call)
    }
    fn abi(&self) -> &AbiFacts {
        self.inner.abi()
    }
    fn cycle_scratch(&self, class: RegClass) -> u8 {
        self.inner.cycle_scratch(class)
    }
    fn flags_assignment_tag(&self) -> u8 {
        self.inner.flags_assignment_tag()
    }
    fn fixed_assembly_registers(&self) -> &'static [u8] {
        self.inner.fixed_assembly_registers()
    }
    fn clobber_classes(&self) -> &'static [RegClass] {
        self.inner.clobber_classes()
    }
    fn fixed_binding_spelling(&self, number: u8) -> String {
        self.inner.fixed_binding_spelling(number)
    }
    fn instruction_clobbers(&self, inst: &MInst) -> &'static [u8] {
        if matches!(
            inst,
            MInst::Binary {
                op: BinOp::UDiv,
                ..
            }
        ) {
            self.clobbers
        } else {
            &[]
        }
    }
}

fn r(id: u32) -> VReg {
    VReg::new(id, RegClass::Gpr64)
}

fn divide(dst: u32, lhs: u32, rhs: u32) -> MInst {
    MInst::Binary {
        op: BinOp::UDiv,
        width: Width::X,
        dst: r(dst),
        lhs: r(lhs),
        rhs: r(rhs),
    }
}

fn input(held_values: u32) -> MFunction {
    let mut insts: Vec<_> = (0..held_values + 2)
        .map(|id| MInst::MovImm {
            dst: r(id),
            imm: u64::from(id + 1),
        })
        .collect();
    let mut result = held_values + 2;
    insts.push(divide(result, held_values, held_values + 1));
    for id in 0..held_values {
        insts.push(MInst::Binary {
            op: BinOp::Add,
            width: Width::X,
            dst: r(result + 1),
            lhs: r(result),
            rhs: r(id),
        });
        result += 1;
    }
    MFunction {
        name: "preserve_values".into(),
        blocks: vec![MBlock {
            id: 0,
            args: vec![],
            insts,
            term: MTerm::Ret {
                values: vec![r(result)],
            },
        }],
    }
}

#[test]
fn operands_and_live_values_avoid_instruction_clobbers() {
    let target = ClobberingTarget::new(&[0, 2]);
    for count in [1, 8, 40] {
        let allocated = allocate(&target, &input(count)).unwrap();
        verify_allocation(&target, &allocated).unwrap();
        for inst in allocated.blocks.iter().flat_map(|block| &block.insts) {
            let clobbers = target.instruction_clobbers(inst);
            for reg in inst.uses().into_iter().chain(inst.defs()) {
                assert!(!clobbers.contains(&allocated.assignment[&reg.id]));
            }
        }
        if count == 40 {
            assert!(allocated.spilled > 0);
        }
    }
}

#[test]
fn forged_input_and_output_in_a_clobbered_register_are_refused() {
    let target = ClobberingTarget::new(&[0, 2]);
    let allocated = allocate(&target, &input(1)).unwrap();
    let inst = allocated.blocks[0]
        .insts
        .iter()
        .find(|inst| !target.instruction_clobbers(inst).is_empty())
        .unwrap();
    for reg in inst.uses().into_iter().chain(inst.defs()) {
        for number in [0, 2] {
            let mut forged = allocated.clone();
            forged.assignment.insert(reg.id, number);
            let error = verify_allocation(&target, &forged).unwrap_err();
            assert_eq!(error.code, "E4020");
        }
    }
}

#[test]
fn a_value_live_across_an_instruction_is_invalidated_by_its_clobber() {
    const REGISTERS: [u8; 31] = [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
        25, 26, 27, 28, 29, 30,
    ];
    let allocated = allocate(&ClobberingTarget::new(&[]), &input(1)).unwrap();
    let number = usize::from(allocated.assignment[&0]);
    let target = ClobberingTarget::new(&REGISTERS[number..number + 1]);
    for inst in allocated.blocks[0]
        .insts
        .iter()
        .filter(|inst| !target.instruction_clobbers(inst).is_empty())
    {
        for reg in inst.uses().into_iter().chain(inst.defs()) {
            assert_ne!(usize::from(allocated.assignment[&reg.id]), number);
        }
    }
    let error = verify_allocation(&target, &allocated).unwrap_err();
    assert_eq!(error.code, "E4020");
    assert!(
        error.detail.contains("read before it is written"),
        "{error:?}"
    );
}

#[test]
fn an_instruction_clobber_requires_a_callee_saved_slot() {
    let target = ClobberingTarget::new(&[19]);
    let mut allocated = allocate(&target, &input(1)).unwrap();
    verify_allocation(&target, &allocated).unwrap();
    assert!(allocated.used_callee_saved.contains(&19));
    allocated.used_callee_saved.retain(|number| *number != 19);
    let error = verify_allocation(&target, &allocated).unwrap_err();
    assert!(
        error.detail.contains("callee-saved register 19"),
        "{error:?}"
    );
}

#[test]
fn an_empty_clobber_table_preserves_allocation() {
    let source = input(40);
    let target = ClobberingTarget::new(&[]);
    let existing = evocc_mir::allocate_for(Target::Linux, &source).unwrap();
    assert_eq!(allocate(&target, &source).unwrap(), existing);
}

#[test]
fn reload_reuse_preserves_values_across_clobbering_instructions() {
    let target = ClobberingTarget::new(&[0, 2]);
    for copy_hints in [false, true] {
        let allocated = allocate_with_options(
            &target,
            &input(40),
            AllocationOptions {
                copy_hints,
                reload_reuse: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(allocated.spilled > 0);
        verify_allocation(&target, &allocated).unwrap();
    }
}
