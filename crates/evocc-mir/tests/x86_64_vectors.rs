//! GNU vectors on x86-64 (M6b, EvoMIR 2.7 and 6). A vector of 1, 2 or 4 bytes
//! is a `gpr32`, one of 8 bytes a `simd64` and one of 16 bytes a `vec128`. The
//! class `vec128` has the registers of an `f80`, which is a `simd128`, and no
//! x87 form takes it.

use evocc_mir::generic::abi::ArgumentPlacement;
use evocc_mir::{lower_module_for, MInst, RegClass, Target};

/// A function of `params` that runs `body`; `traps` is whether the body can.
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

const V4: &str = "vec<4, bits<32>>";

#[test]
fn a_vector_has_the_class_of_its_size() {
    for (ty, class) in [
        ("vec<1, bits<8>>", RegClass::Gpr32),
        ("vec<2, bits<16>>", RegClass::Gpr32),
        ("vec<1, bits<32>>", RegClass::Gpr32),
        ("vec<2, bits<32>>", RegClass::Simd64),
        ("vec<1, bits<64>>", RegClass::Simd64),
        (V4, RegClass::Vec128),
        ("vec<2, f64>", RegClass::Vec128),
    ] {
        let source = module(&[ty], "    ret %v0\n", ty, false);
        let lowered = lower_module_for(Target::LinuxX86_64, &source, &|_| false).unwrap();
        assert_eq!(lowered.functions[0].blocks[0].args[0].class, class, "{ty}");
        evocc_mir::validate_module(&lowered).unwrap();
    }
}

/// The ninth SSE argument finds no register. It takes a stack slot aligned to
/// 16, as `long double` does.
#[test]
fn the_ninth_vector_argument_takes_an_aligned_stack_slot() {
    let params = vec![V4; 9];
    let source = module(&params, "    ret %v8\n", V4, false);
    let lowered = lower_module_for(Target::LinuxX86_64, &source, &|_| false).unwrap();
    let entry = &lowered.functions[0].blocks[0];
    assert_eq!(
        entry.insts[0],
        MInst::ArgPlacement {
            arguments: vec![ArgumentPlacement::Stack {
                argument: 8,
                align: 16
            }]
        }
    );
    assert!(entry.args.iter().all(|arg| arg.class == RegClass::Vec128));
}

#[test]
fn a_vector_result_is_no_x87_value() {
    let text = format!(
        "declare @g({V4}, mem<all>, world) -> ({V4}, mem<all>, world) cc = target_default\n\n\
         func @f(%arg0: {V4}, %arg1: mem<all>, %arg2: world) -> ({V4}, mem<all>, world) cc = target_default\n\
         \x20   effects {{ reads={{all}}, writes={{all}}, volatile=true, atomic=true, io=true, fenv=true, may_trap=true, may_unwind=true }}\n\
         {{\n^entry(%v0: {V4}, %v1: mem<all>, %v2: world):\n\
         \x20   (%v3, %v4, %v5) = call @g(%v0, %v1, %v2)\n    ret %v3, %v4, %v5\n}}\n"
    );
    let source = evocc_evoir::parse_section9_module(text.as_bytes()).unwrap();
    let assembly =
        evocc_mir::native::compile_module_for(Target::LinuxX86_64, &source, &|_| true).unwrap();
    for x87 in ["fstp", "fld", "fxch", "fninit"] {
        assert!(!assembly.contains(x87), "{x87}: {assembly}");
    }
    assert!(assembly.contains("call g"), "{assembly}");
}

#[test]
fn an_extract_checks_its_index_and_goes_through_the_red_zone() {
    let body = "    %v2 = vec.extract %v0, %v1 : bits<32>\n    ret %v2\n";
    let source = module(&[V4, "bits<64>"], body, "bits<32>", true);
    let assembly =
        evocc_mir::native::compile_module_for(Target::LinuxX86_64, &source, &|_| true).unwrap();
    assert!(assembly.contains("cmpq $4,"), "{assembly}");
    assert!(assembly.contains("ud1l 3011(%eax), %eax"), "{assembly}");
    assert!(assembly.contains("movups %xmm0, -16(%rsp)"), "{assembly}");
    assert!(assembly.contains(",4), %e"), "{assembly}");
}

#[test]
fn a_pack_of_sixteen_lanes_joins_them_in_two_words() {
    let mut params = vec!["bits<8>"; 16];
    params.push("bits<64>");
    let lanes = (0..16)
        .map(|i| format!("%v{i}"))
        .collect::<Vec<_>>()
        .join(", ");
    let body = format!(
        "    %v17 = vec.pack {lanes} : vec<16, bits<8>>\n    %v18 = vec.extract %v17, %v16 : bits<8>\n    ret %v18\n"
    );
    let source = module(&params, &body, "bits<8>", true);
    let assembly =
        evocc_mir::native::compile_module_for(Target::LinuxX86_64, &source, &|_| true).unwrap();
    assert!(assembly.matches("movq %r").count() >= 2, "{assembly}");
    assert!(assembly.contains("movups -16(%rsp), %xmm"), "{assembly}");
}

#[test]
fn the_text_of_a_vec128_register_reads_back() {
    let source = module(&[V4], "    ret %v0\n", V4, false);
    let lowered = lower_module_for(Target::LinuxX86_64, &source, &|_| false).unwrap();
    let text = evocc_mir::render_module(&lowered);
    assert!(text.contains(":vec128"), "{text}");
    assert_eq!(evocc_mir::parse_module(&text).unwrap(), lowered);
}

/// GCC 14 and Clang 19 pass a vector of one `float` lane differently, so a
/// parameter or a result of it is E4002 on every Linux target. The message
/// names the vector, not the ABI of another target.
#[test]
fn a_four_byte_floating_vector_is_refused_at_the_call_boundary() {
    let ty = "vec<1, f32>";
    let source = module(&[ty], "    ret %v0\n", ty, false);
    let refusals = lower_module_for(Target::LinuxX86_64, &source, &|_| false).unwrap_err();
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
