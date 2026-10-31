//! D34: the allocation verifier refuses a value in a register that its target
//! does not allocate (EvoMIR Section 9.2). A forged assignment puts a
//! temporary, the sum of two arguments that a second sum reads, in each
//! reserved register of each target, one function at a time. The temporary is
//! no argument and no result, so no ABI rule constrains where it sits.

use evocc_evoir::FloatingOp;
use evocc_mir::generic::register::RegisterBank;
use evocc_mir::isa::{aarch64, riscv64, x86_64};
use evocc_mir::{
    allocate_for, out_of_ssa, verify_allocation_for, Allocated, BinOp, MBlock, MFunction, MInst,
    MTerm, RegClass, Target, VReg, VerifierRefusal, Width,
};
use evocc_types::FloatKind;

fn integer_sum() -> MFunction {
    let w = |id| VReg::new(id, RegClass::Gpr32);
    MFunction {
        name: "sum".to_owned(),
        blocks: vec![MBlock {
            id: 0,
            args: vec![w(0), w(1)],
            insts: vec![
                MInst::Binary {
                    op: BinOp::Add,
                    dst: w(2),
                    lhs: w(0),
                    rhs: w(1),
                    width: Width::W,
                },
                MInst::Binary {
                    op: BinOp::Add,
                    dst: w(3),
                    lhs: w(2),
                    rhs: w(0),
                    width: Width::W,
                },
            ],
            term: MTerm::Ret { values: vec![w(3)] },
        }],
    }
}

fn float_sum() -> MFunction {
    let d = |id| VReg::new(id, RegClass::Simd64);
    MFunction {
        name: "float_sum".to_owned(),
        blocks: vec![MBlock {
            id: 0,
            args: vec![d(0), d(1)],
            insts: vec![
                MInst::Floating {
                    strict: false,
                    integer_bits: 0,
                    dst: d(2),
                    op: FloatingOp::Add,
                    kind: FloatKind::F64,
                    args: vec![d(0), d(1)],
                },
                MInst::Floating {
                    strict: false,
                    integer_bits: 0,
                    dst: d(3),
                    op: FloatingOp::Add,
                    kind: FloatKind::F64,
                    args: vec![d(2), d(0)],
                },
            ],
            term: MTerm::Ret { values: vec![d(3)] },
        }],
    }
}

/// The temporary: the value that the first sum defines.
fn result(allocated: &Allocated) -> u32 {
    allocated
        .blocks
        .iter()
        .flat_map(|block| &block.insts)
        .find_map(|inst| match inst {
            MInst::Binary { dst, .. } | MInst::Floating { dst, .. } => Some(dst.id),
            _ => None,
        })
        .expect("the function adds")
}

/// The verifier's answer when the temporary sits in register `number`.
fn forged(target: Target, function: &MFunction, number: u8) -> Result<(), VerifierRefusal> {
    let mut allocated = allocate_for(target, &out_of_ssa(function)).expect("allocation");
    verify_allocation_for(target, &allocated).expect("the allocator's own assignment is sound");
    let value = result(&allocated);
    allocated.assignment.insert(value, number);
    verify_allocation_for(target, &allocated)
}

fn refuses_every_reserved_register(
    target: Target,
    reserved: &[u8],
    gpr: RegisterBank,
    simd: RegisterBank,
) {
    let mut refused = 0;
    for &number in reserved {
        let function = if gpr.contains(number) {
            integer_sum()
        } else {
            assert!(simd.contains(number), "register {number} is in no bank");
            float_sum()
        };
        let refusal = forged(target, &function, number).expect_err(&format!(
            "{target:?}: register {number} is reserved and held the temporary"
        ));
        assert_eq!(refusal.code, "E4020", "{target:?} register {number}");
        assert!(
            refusal.detail.contains(&format!(
                "is in register {number}, which the target does not allocate"
            )),
            "{target:?} register {number}: {}",
            refusal.detail
        );
        refused += 1;
    }
    assert_eq!(refused, reserved.len());
}

#[test]
fn aarch64_refuses_the_scratch_platform_frame_and_link_registers() {
    // x16 and x17 are the scratch pair, x18 is the platform register, x29 the
    // frame pointer and x30 the link register; v8 to v15 keep only their low
    // halves and v30 and v31 are the scratch pair.
    for target in [Target::Darwin, Target::Linux] {
        refuses_every_reserved_register(
            target,
            &aarch64::regfile::RESERVED,
            aarch64::regfile::GPR_BANK,
            aarch64::regfile::SIMD_BANK,
        );
    }
}

#[test]
fn riscv64_refuses_the_zero_stack_pointer_and_scratch_registers() {
    // x0 to x8 hold zero, ra, sp, gp, tp, the scratch registers t0 to t2 and
    // the frame pointer; x28 is the scratch register t3.
    refuses_every_reserved_register(
        Target::LinuxRiscv64,
        &riscv64::regfile::RESERVED,
        riscv64::regfile::GPR_BANK,
        riscv64::regfile::SIMD_BANK,
    );
}

#[test]
fn x86_64_refuses_the_stack_and_frame_pointers_and_scratch_registers() {
    // rsp, rbp, r10 and r11, and xmm14 and xmm15.
    refuses_every_reserved_register(
        Target::LinuxX86_64,
        &x86_64::regfile::RESERVED,
        x86_64::regfile::GPR_BANK,
        x86_64::regfile::SIMD_BANK,
    );
}
