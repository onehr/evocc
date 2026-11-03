//! GNU vectors on RISC-V64 (M6b, EvoMIR 2.7 and 6). RV64GC has no vector
//! register, so a vector is its bits in general registers: 1, 2 or 4 bytes in
//! a `gpr32`, 8 bytes in a `gpr64` and 16 bytes in two. A pack joins lanes
//! with shifts and `or`, and `vec.extract` shifts the lane down and masks it,
//! after a check of the index that stops with `E3011`.

use evocc_mir::{compile_module_for, lower_module_for, RegClass, Target};

const RISCV64: Target = Target::LinuxRiscv64;

fn module(params: &[&str], body: &str, result: &str, traps: bool) -> evocc_evoir::Module {
    let list = params
        .iter()
        .enumerate()
        .map(|(i, ty)| format!("%arg{i}: {ty}"))
        .collect::<Vec<_>>()
        .join(", ");
    let entry = params
        .iter()
        .enumerate()
        .map(|(i, ty)| format!("%v{i}: {ty}"))
        .collect::<Vec<_>>()
        .join(", ");
    let text = format!(
        "func @f({list}) -> ({result}) cc = target_default\n    effects {{ reads={{}}, writes={{}}, volatile=false, atomic=false, io=false, fenv=false, may_trap={traps}, may_unwind=false }}\n{{\n^entry({entry}):\n{body}}}\n"
    );
    evocc_evoir::parse_section9_module(text.as_bytes()).unwrap()
}

fn assembly(source: &evocc_evoir::Module) -> String {
    compile_module_for(RISCV64, source, &|_| true).unwrap()
}

#[test]
fn a_vector_is_in_general_registers() {
    // An entry argument is a `gpr64` register of the calling convention; the
    // value of a narrow vector is a `gpr32` inside.
    for (ty, classes) in [
        ("vec<1, bits<8>>", vec![RegClass::Gpr64]),
        ("vec<4, bits<8>>", vec![RegClass::Gpr64]),
        ("vec<2, bits<32>>", vec![RegClass::Gpr64]),
        ("vec<1, bits<64>>", vec![RegClass::Gpr64]),
        ("vec<2, f64>", vec![RegClass::Gpr64, RegClass::Gpr64]),
        ("vec<4, bits<32>>", vec![RegClass::Gpr64, RegClass::Gpr64]),
    ] {
        let source = module(&[ty], "    ret %v0\n", ty, false);
        let lowered = lower_module_for(RISCV64, &source, &|_| false).unwrap();
        let args: Vec<_> = lowered.functions[0].blocks[0]
            .args
            .iter()
            .map(|arg| arg.class)
            .collect();
        assert_eq!(args, classes, "{ty}");
        evocc_mir::validate_module(&lowered).unwrap();
        let text = assembly(&source);
        for register in ["fa0", "ft0", "v0", "vsetvli"] {
            assert!(!text.contains(register), "{register} in {text}");
        }
    }
}

#[test]
fn an_extract_checks_its_index_and_shifts_the_lane_down() {
    let body = "    %v2 = vec.extract %v0, %v1 : bits<16>\n    ret %v2\n";
    for ty in ["vec<4, bits<16>>", "vec<8, bits<16>>"] {
        let source = module(&[ty, "bits<64>"], body, "bits<16>", true);
        let text = assembly(&source);
        assert!(text.contains("bltu"), "{text}");
        assert!(text.contains("ebreak"), "{text}");
        assert!(text.contains("slli t0, a1, 4"), "{text}");
        assert!(text.contains("srl t0, "), "{text}");
    }
}

#[test]
fn a_pack_of_four_lanes_is_shifts_and_or() {
    let body = "    %v4 = vec.pack %v0, %v1, %v2, %v3 : vec<4, bits<16>>\n    ret %v4\n";
    let source = module(&["bits<16>"; 4], body, "vec<4, bits<16>>", false);
    let text = assembly(&source);
    assert!(text.contains("slli"), "{text}");
    assert!(text.contains("or "), "{text}");
    assert!(!text.contains("ebreak"), "{text}");
}

#[test]
fn the_second_half_of_a_sixteen_byte_vector_is_picked_by_the_index() {
    let body = "    %v2 = vec.extract %v0, %v1 : bits<8>\n    ret %v2\n";
    let source = module(&["vec<16, bits<8>>", "bits<64>"], body, "bits<8>", true);
    let text = assembly(&source);
    // The index is compared with the lanes of a word, and the word is selected.
    assert!(text.contains("ebreak"), "{text}");
    assert!(text.matches("srl t0").count() == 1, "{text}");
}

/// GCC 14 and Clang 19 pass a vector of one `float` lane differently, so a
/// parameter or a result of it is E4002 on every Linux target. The message
/// names the vector, not the ABI of another target.
#[test]
fn a_four_byte_floating_vector_is_refused_at_the_call_boundary() {
    let ty = "vec<1, f32>";
    let source = module(&[ty], "    ret %v0\n", ty, false);
    let refusals = lower_module_for(RISCV64, &source, &|_| false).unwrap_err();
    assert!(!refusals.is_empty());
    for refusal in &refusals {
        assert_eq!(refusal.code, "E4002", "{}", refusal.message());
        assert!(
            refusal.detail.contains("4-byte floating vector"),
            "{}",
            refusal.message()
        );
        assert!(!refusal.detail.contains("AAPCS64"), "{}", refusal.message());
    }
}
