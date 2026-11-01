//! `strict_floating.rs` for x86-64: the same programs, lowered for
//! `x86_64-unknown-linux-gnu`, interpreted with the model of that target, and
//! checked in the instructions that SSE2 gives them.

use evocc_evoir::parse_section9_module;
use evocc_mir::{
    compile_module_for, lower_module_for, parse_module, render_module, MirLimits, MirValue, Target,
};
use evocc_types::floating::{FpEnvironment, FpRounding, FpStatus};
use evocc_types::TargetDataLayout;

const ADD: &str = include_str!("../../../tests/fixtures/floating-strict-world.evoir");
const X86: Target = Target::LinuxX86_64;

fn value(bits: u128) -> MirValue {
    let mut representation = evocc_memory::ObjectRepresentation::uninitialized(8).unwrap();
    representation
        .write_integer(0, 8, Some(bits), evocc_memory::ByteOrder::Little)
        .unwrap();
    MirValue::Vector(representation)
}

fn lowered(text: &str) -> (evocc_evoir::Module, evocc_mir::MModule) {
    let ir = parse_section9_module(text.as_bytes()).unwrap();
    let machine = lower_module_for(X86, &ir, &|_| false).unwrap();
    (ir, machine)
}

fn interpret(
    machine: &evocc_mir::MModule,
    entry: &str,
    args: &[MirValue],
    environment: FpEnvironment,
) -> Result<evocc_mir::MirOutcome, evocc_mir::MirError> {
    evocc_mir::interp::interpret_module_with_fp_environment(
        machine,
        entry,
        args,
        MirLimits::new(1000),
        environment,
        &TargetDataLayout::x86_64_unknown_linux_gnu(),
    )
}

#[test]
fn strict_hosted_wide_helpers_keep_mode_status_and_total_raw_conversion() {
    let (ir, machine) = lowered(include_str!(
        "../../../tests/fixtures/floating-strict-wide.evoir"
    ));
    let text = render_module(&machine);
    assert!(
        text.contains("bl.strict_fp @__floatuntidf") && text.contains("fp.env.check.strict"),
        "{text}"
    );
    assert_eq!(parse_module(&text).unwrap(), machine);
    assert!(evocc_mir::validate_module(
        &parse_module(&text.replace("__floatuntidf", "unqualified")).unwrap()
    )
    .is_err());
    let asm = compile_module_for(X86, &ir, &|_| true).unwrap();
    assert!(asm.contains("call __floatuntidf") && asm.contains("call __fixdfti"));
    for rounding in [
        FpRounding::NearestEven,
        FpRounding::Upward,
        FpRounding::Downward,
        FpRounding::TowardZero,
    ] {
        let env = FpEnvironment {
            rounding,
            flags: FpStatus::DIV_BY_ZERO,
        };
        let result = interpret(
            &machine,
            "strict_wide_from",
            &[MirValue::Int(1), MirValue::Int(1)],
            env,
        )
        .unwrap();
        assert_eq!(
            result.results[0],
            value(0x43f0000000000000 + u128::from(rounding == FpRounding::Upward))
        );
        assert_eq!(
            result.world.fp_environment().flags,
            FpStatus::DIV_BY_ZERO.union(FpStatus::INEXACT)
        );
        for (input, lo, hi, status) in [
            (0x3ff8000000000000, 1, 0, FpStatus::INEXACT),
            (0x43f0000000000000, 0, 1, FpStatus::NONE),
            (0x7ff8000000000011, 0, 0, FpStatus::INVALID),
            (0x7ff0000000000011, 0, 0, FpStatus::INVALID),
            (0x47e0000000000000, 0, 0, FpStatus::INVALID),
        ] {
            let result = interpret(&machine, "strict_wide_to", &[value(input)], env).unwrap();
            assert_eq!(result.results, vec![MirValue::Int(lo), MirValue::Int(hi)]);
            assert_eq!(
                result.world.fp_environment().flags,
                FpStatus::DIV_BY_ZERO.union(status)
            );
        }
    }
}

#[test]
fn machine_strictness_survives_text_execution_and_allocation() {
    let (ir, machine) = lowered(ADD);
    let text = render_module(&machine);
    assert!(text.contains("fp.strict.add.f64"));
    assert_eq!(parse_module(&text).unwrap(), machine);
    let result = interpret(
        &machine,
        "strict_add",
        &[value(0x3ff0000000000000), value(0x3ca0000000000000)],
        FpEnvironment {
            rounding: FpRounding::Upward,
            flags: FpStatus::DIV_BY_ZERO,
        },
    )
    .unwrap();
    assert_eq!(result.results[0], value(0x3ff0000000000001));
    assert_eq!(
        result.world.fp_environment().flags,
        FpStatus::DIV_BY_ZERO.union(FpStatus::INEXACT)
    );
    let assembly = compile_module_for(X86, &ir, &|_| true).unwrap();
    assert!(assembly.contains("andl $0x9fc0, %r10d"));
    assert!(assembly.contains("addsd "));
    // The code reads MXCSR and never writes it.
    assert!(assembly.contains("stmxcsr -4(%rsp)") && !assembly.contains("ldmxcsr"));
}

#[test]
fn explicit_fma_and_strict_ordered_comparisons_select_distinct_instructions() {
    let compare = ADD
        .replace("-> (f64, mem<all>, world)", "-> (bits<1>, mem<all>, world)")
        .replace(
            "fp.strict.add %v3, %v0, %v1 : f64",
            "fp.strict.olt %v3, %v0, %v1 : bits<1>",
        );
    let (ir, _) = lowered(&compare);
    let assembly = compile_module_for(X86, &ir, &|_| true).unwrap();
    assert!(assembly.contains("comisd ") && !assembly.contains("ucomisd "));
    let quiet = compare.replace("fp.strict.olt", "fp.strict.quiet_olt");
    let (ir, _) = lowered(&quiet);
    let assembly = compile_module_for(X86, &ir, &|_| true).unwrap();
    assert!(assembly.contains("ucomisd "));
    // Baseline x86-64 has no fused multiply-add: the hosted `fma` rounds once.
    let fused = ADD.replace(
        "fp.strict.add %v3, %v0, %v1",
        "fp.strict.fma %v3, %v0, %v1, %v0",
    );
    let (ir, machine) = lowered(&fused);
    let text = render_module(&machine);
    assert!(text.contains("bl.strict_fp @fma"), "{text}");
    assert_eq!(parse_module(&text).unwrap(), machine);
    let assembly = compile_module_for(X86, &ir, &|_| true).unwrap();
    assert!(assembly.contains("call fma") && !assembly.contains("vfmadd"));
    let result = interpret(
        &machine,
        "strict_add",
        &[value(0x3ff0000000000000), value(0x3ca0000000000000)],
        FpEnvironment {
            rounding: FpRounding::Upward,
            flags: FpStatus::NONE,
        },
    )
    .unwrap();
    // 1 * 2^-53 + 1 rounds up: the single rounding of the fused operation.
    assert_eq!(result.results[0], value(0x3ff0000000000001));
}

#[test]
fn strict_conversion_keeps_semantic_integer_width_and_pure_guard_status() {
    let (ir, machine) = lowered(include_str!(
        "../../../tests/fixtures/floating-strict-conversions.evoir"
    ));
    let text = render_module(&machine);
    assert!(text.contains("fp.strict.to_signed.i8.f64"));
    assert_eq!(parse_module(&text).unwrap(), machine);
    for (input, expected, flags) in [
        (0x405fe00000000000, 127, FpStatus::INEXACT),
        (0x4060000000000000, 0, FpStatus::INVALID),
        (0xc060100000000000, 128, FpStatus::INEXACT),
        (0x7ff0000000000011, 0, FpStatus::INVALID),
    ] {
        let environment = FpEnvironment {
            rounding: FpRounding::Upward,
            flags: FpStatus::DIV_BY_ZERO,
        };
        let result = interpret(&machine, "strict_trunc", &[value(input)], environment).unwrap();
        assert_eq!(result.results[0], MirValue::Int(expected));
        assert_eq!(
            result.world.fp_environment().flags,
            flags.union(FpStatus::DIV_BY_ZERO)
        );
        let guard = interpret(&machine, "defined_only", &[value(input)], environment).unwrap();
        assert_eq!(guard.world.fp_environment(), environment);
    }
    let assembly = compile_module_for(X86, &ir, &|_| true).unwrap();
    // A NaN is told by its bits, the range by two quiet compares, and the
    // invalid status comes from zero divided by zero.
    assert!(assembly.contains("movabsq $0xffe0000000000000"));
    assert!(assembly.contains("cvttsd2si"));
    assert!(assembly.contains("divsd %xmm14, %xmm14"));
}

#[test]
fn dynamic_rounding_admission_is_not_reused_as_a_fixed_environment_check() {
    let strict_first = ADD.replace(
        "    ret %v4,",
        "    %v6 = fp.add %v4, %v1 : f64\n    ret %v6,",
    );
    let (ir, machine) = lowered(&strict_first);
    let error = interpret(
        &machine,
        "strict_add",
        &[value(0x3ff0000000000000), value(0x3ca0000000000000)],
        FpEnvironment {
            rounding: FpRounding::Upward,
            flags: FpStatus::NONE,
        },
    )
    .unwrap_err();
    assert!(
        matches!(error, evocc_mir::MirError::Memory { code: "E3064", .. }),
        "{error:?}"
    );
    let assembly = compile_module_for(X86, &ir, &|_| true).unwrap();
    assert_eq!(assembly.matches("stmxcsr -4(%rsp)").count(), 2);
    assert_eq!(assembly.matches("andl $0x9fc0, %r10d").count(), 1);
    assert_eq!(assembly.matches("andl $0xffc0, %r10d").count(), 1);
    let fixed_first = ADD.replace(
        "    (%v4, %v5) = fp.strict.add %v3, %v0, %v1 : f64",
        "    %v6 = fp.add %v0, %v1 : f64\n    (%v4, %v5) = fp.strict.add %v3, %v6, %v1 : f64",
    );
    let (ir, _) = lowered(&fixed_first);
    let assembly = compile_module_for(X86, &ir, &|_| true).unwrap();
    assert_eq!(assembly.matches("stmxcsr -4(%rsp)").count(), 1);
    assert!(!assembly.contains("andl $0x9fc0"));
}
