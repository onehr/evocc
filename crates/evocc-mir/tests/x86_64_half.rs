//! Binary16 on x86-64 (M6b, EvoMIR Section 1.5). A half crosses a call in the
//! low 16 bits of an SSE register, is its bits in a `gpr32` inside, and
//! converts through the libgcc helper that GCC 14 and Clang 19 call.
//! `crates/evocc/tests/x86_64_half_boundary.rs` runs the pairs.

use evocc_mir::{compile_module_for, lower_module_for, RegClass, Target};

const X86_64: Target = Target::LinuxX86_64;
const NONE: &str = "effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }";

/// A function of `types` that returns `result`. `body` gets the number `n` of
/// the values: `%v{n}` is the memory token, `%v{n + 1}` the world token and
/// `%v{n + 2}` the first value that the body defines.
fn module(types: &[&str], result: &str, body: &dyn Fn(usize) -> String) -> evocc_evoir::Module {
    let n = types.len();
    let parameters: Vec<String> = types
        .iter()
        .enumerate()
        .map(|(i, ty)| format!("%arg{i}: {ty}"))
        .chain([
            format!("%arg{n}: mem<all>"),
            format!("%arg{}: world", n + 1),
        ])
        .collect();
    let entry: Vec<String> = types
        .iter()
        .enumerate()
        .map(|(i, ty)| format!("%v{i}: {ty}"))
        .chain([format!("%v{n}: mem<all>"), format!("%v{}: world", n + 1)])
        .collect();
    let text = format!(
        "func @f({}) -> ({result}, mem<all>, world) cc = target_default\n    {NONE}\n{{\n^entry({}):\n{}}}\n",
        parameters.join(", "),
        entry.join(", "),
        body(n)
    );
    evocc_evoir::parse_section9_module(text.as_bytes()).unwrap()
}

fn assembly(source: &evocc_evoir::Module) -> String {
    compile_module_for(X86_64, source, &|_| true).unwrap()
}

#[test]
fn a_half_argument_arrives_in_an_sse_register() {
    let source = module(&["f16", "f16"], "f16", &|n| {
        format!("    ret %v1, %v{n}, %v{}\n", n + 1)
    });
    let lowered = lower_module_for(X86_64, &source, &|_| false).unwrap();
    let classes: Vec<_> = lowered.functions[0].blocks[0]
        .args
        .iter()
        .map(|arg| arg.class)
        .collect();
    assert_eq!(classes, vec![RegClass::Simd32, RegClass::Simd32]);
}

#[test]
fn a_conversion_of_a_half_calls_the_libgcc_helper() {
    for (to, helper) in [("f32", "__extendhfsf2"), ("f64", "__extendhfdf2")] {
        let source = module(&["f16"], to, &|n| {
            format!(
                "    %v{} = fp.convert %v0 : {to}\n    ret %v{}, %v{n}, %v{}\n",
                n + 2,
                n + 2,
                n + 1
            )
        });
        let text = assembly(&source);
        assert!(text.contains(&format!("call {helper}")), "{text}");
    }
    for (from, helper) in [("f32", "__truncsfhf2"), ("f64", "__truncdfhf2")] {
        let source = module(&[from], "f16", &|n| {
            format!(
                "    %v{} = fp.convert %v0 : f16\n    ret %v{}, %v{n}, %v{}\n",
                n + 2,
                n + 2,
                n + 1
            )
        });
        let text = assembly(&source);
        assert!(text.contains(&format!("call {helper}")), "{text}");
    }
}

#[test]
fn an_integer_converts_to_a_half_through_binary64() {
    let source = module(&["bits<32>"], "f16", &|n| {
        format!(
            "    %v{} = fp.from_signed %v0 : f16\n    ret %v{}, %v{n}, %v{}\n",
            n + 2,
            n + 2,
            n + 1
        )
    });
    let text = assembly(&source);
    assert!(text.contains("cvtsi2sd"), "{text}");
    assert!(text.contains("call __truncdfhf2"), "{text}");
}
