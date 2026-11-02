//! Section 9.1, instrument one, for the x87 forms of x86-64: the EvoMIR
//! interpreter executes the lowered function on the same inputs as the EvoIR
//! interpreter, and the two must agree on the results. An `f80` enters and
//! leaves as a `bits<128>`, so that the lane of the entry function passes
//! integers. An operand of non-canonical encoding stops both.

use evocc_evoir::{
    interpret_module_with_fp_environment, parse_section9_module, InterpreterLimits, RuntimeValue,
};
use evocc_mir::{lane, lower_module_for, MirLimits, Target};
use evocc_types::{floating::FpEnvironment, EvoIRType, Region, TargetDataLayout};

const HEADER: &str = "func @main(%arg0: bits<128>, %arg1: bits<128>, %arg2: mem<all>, %arg3: world) -> (bits<128>, mem<all>, world) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: bits<128>, %v1: bits<128>, %v2: mem<all>, %v3: world):
    %v4 = fp.from_bits %v0 : f80
    %v5 = fp.from_bits %v1 : f80
";

/// A function whose body, after the two operands, is `body`; it returns `%v9`.
fn function(body: &str) -> String {
    format!("{HEADER}{body}    ret %v9, %v2, %v3\n}}\n")
}

fn forms() -> Vec<(&'static str, String)> {
    let binary = |op: &str| {
        function(&format!(
            "    %v6 = fp.{op} %v4, %v5 : f80\n    %v9 = fp.to_bits %v6 : bits<128>\n"
        ))
    };
    let compare = |op: &str| {
        function(&format!(
            "    %v6 = fp.{op} %v4, %v5 : bits<1>\n    %v9 = zext.bits<128> %v6\n"
        ))
    };
    vec![
        ("add", binary("add")),
        ("sub", binary("sub")),
        ("mul", binary("mul")),
        ("div", binary("div")),
        ("neg", function("    %v6 = fp.neg %v4 : f80\n    %v9 = fp.to_bits %v6 : bits<128>\n")),
        ("olt", compare("olt")),
        ("oge", compare("oge")),
        ("oeq", compare("oeq")),
        ("une", compare("une")),
        (
            "through float",
            function(
                "    %v6 = fp.convert %v4 : f32\n    %v7 = fp.convert %v6 : f80\n    %v9 = fp.to_bits %v7 : bits<128>\n",
            ),
        ),
        (
            "through double",
            function(
                "    %v6 = fp.convert %v4 : f64\n    %v7 = fp.convert %v6 : f80\n    %v9 = fp.to_bits %v7 : bits<128>\n",
            ),
        ),
        (
            "to signed",
            function("    %v6 = fp.to_signed %v4 : bits<64>\n    %v9 = zext.bits<128> %v6\n"),
        ),
        (
            "to unsigned",
            function("    %v6 = fp.to_unsigned %v4 : bits<32>\n    %v9 = zext.bits<128> %v6\n"),
        ),
        (
            "from unsigned",
            function(
                "    %v6 = trunc.bits<64> %v0\n    %v7 = fp.from_unsigned %v6 : f80\n    %v9 = fp.to_bits %v7 : bits<128>\n",
            ),
        ),
        (
            "through memory",
            function(
                "    (%v6, %v7, %v8) = alloca %v2, %v3 [origin=1, size=16, align=16]\n    \
                 %v10 = access_in_bounds %v7, %v6 [size=10, align=16]\n    \
                 (%v11, %v12) = store %v10, %v8, %v6, %v4\n    \
                 %v13 = access_in_bounds %v11, %v6 [size=10, align=16]\n    \
                 (%v14, %v15, %v16) = load %v13, %v12, %v6 : f80\n    \
                 %v9 = fp.to_bits %v14 : bits<128>\n",
            )
            .replace("ret %v9, %v2, %v3", "ret %v9, %v15, %v16")
            .replace(
                "reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false",
                "reads={all}, writes={all}, volatile=false, atomic=false, io=false, fenv=false, may_trap=true",
            ),
        ),
    ]
}

/// The operands: zeros, units, subnormals, the extremes, infinities, NaNs and
/// the boundaries of the integers.
const OPERANDS: [u128; 22] = [
    0x0000_0000_0000_0000_0000,
    0x8000_0000_0000_0000_0000,
    0x3fff_8000_0000_0000_0000,
    0xbfff_8000_0000_0000_0000,
    0x4000_c000_0000_0000_0000,
    0x0000_0000_0000_0000_0001,
    0x0001_8000_0000_0000_0000,
    0x7ffe_ffff_ffff_ffff_ffff,
    0x7fff_8000_0000_0000_0000,
    0xffff_8000_0000_0000_0000,
    0x7fff_c000_0000_0000_0042,
    0xffff_c000_0000_0000_0000,
    0x7fff_8000_0000_0000_0001,
    0x3fff_8000_0000_0000_0400,
    0x403e_8000_0000_0000_0000,
    0x403d_ffff_ffff_ffff_ffff,
    0xc03e_8000_0000_0000_0000,
    0x401f_ffff_ffff_ffff_ffff,
    0x4020_8000_0000_0000_0000,
    0x4400_8000_0000_0000_0000,
    0x3bff_8000_0000_0000_0000,
    0xbfff_c000_0000_0000_0000,
];

/// An unnormal, a pseudo-denormal, a pseudo-infinity and a pseudo-NaN.
const REFUSED: [u128; 4] = [
    0x3fff_0000_0000_0000_0000,
    0x0000_8000_0000_0000_0001,
    0x7fff_0000_0000_0000_0000,
    0x7fff_0000_0000_0000_0001,
];

fn wide(bits: u128) -> RuntimeValue {
    RuntimeValue::wide(EvoIRType::Bits(128), bits)
}

fn arguments(a: u128, b: u128) -> Vec<RuntimeValue> {
    vec![
        wide(a),
        wide(b),
        RuntimeValue::new(EvoIRType::Mem(Region::All), 0),
        RuntimeValue::new(EvoIRType::World, 0),
    ]
}

/// The EvoIR interpreter with the x86-64 model.
fn reference(
    module: &evocc_evoir::Module,
    args: &[RuntimeValue],
) -> Result<evocc_evoir::InterpreterOutcome, evocc_evoir::InterpreterError> {
    interpret_module_with_fp_environment(
        module,
        "main",
        args,
        &TargetDataLayout::x86_64_unknown_linux_gnu(),
        InterpreterLimits::new(10_000),
        FpEnvironment::default(),
    )
}

#[test]
fn the_two_interpreters_agree_on_every_x87_form() {
    let mut rows = 0;
    for (name, text) in forms() {
        let module =
            parse_section9_module(text.as_bytes()).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let lowered = lower_module_for(Target::LinuxX86_64, &module, &|_| false)
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        for a in OPERANDS {
            for b in OPERANDS {
                let args = arguments(a, b);
                let reference = reference(&module, &args)
                    .unwrap_or_else(|e| panic!("{name} {a:x} {b:x}: {e:?}"));
                let observed = lane::observe_entry_for(
                    Target::LinuxX86_64,
                    &lowered,
                    "main",
                    &args,
                    &[EvoIRType::Bits(128)],
                    MirLimits::new(100_000),
                )
                .unwrap_or_else(|e| panic!("{name} {a:x} {b:x}: {e:?}"));
                assert_eq!(
                    observed.returns[0].value(),
                    reference.return_values[0].value(),
                    "{name} {a:x} {b:x}"
                );
                rows += 1;
            }
        }
    }
    assert!(rows > 6_000, "{rows}");
}

#[test]
fn an_operand_of_non_canonical_encoding_stops_both_interpreters() {
    for (name, text) in forms()
        .into_iter()
        .filter(|(name, _)| *name != "neg" && *name != "through memory")
    {
        let module = parse_section9_module(text.as_bytes()).unwrap();
        let lowered = lower_module_for(Target::LinuxX86_64, &module, &|_| false).unwrap();
        for bad in REFUSED {
            let args = arguments(bad, OPERANDS[2]);
            // The operand `from unsigned` reads is an integer, not an `f80`.
            if name == "from unsigned" {
                continue;
            }
            let reference = reference(&module, &args);
            let observed = lane::observe_entry_for(
                Target::LinuxX86_64,
                &lowered,
                "main",
                &args,
                &[EvoIRType::Bits(128)],
                MirLimits::new(100_000),
            );
            assert_eq!(reference.unwrap_err().code(), "E3007", "{name} {bad:x}");
            assert_eq!(observed.unwrap_err().code(), "E3007", "{name} {bad:x}");
        }
    }
}

#[test]
fn an_x87_value_is_outside_every_other_target() {
    let (_, text) = forms().remove(0);
    let module = parse_section9_module(text.as_bytes()).unwrap();
    for target in [Target::Darwin, Target::Linux, Target::LinuxRiscv64] {
        let refusals = lower_module_for(target, &module, &|_| false).unwrap_err();
        assert!(
            refusals
                .iter()
                .all(|refusal| refusal.code == "E4009" && refusal.detail.contains("x87")),
            "{target:?}: {refusals:?}"
        );
    }
}

/// The product and the quotient of complex values call a helper: `__mulsc3`
/// returns its two floats in one register, and `__mulxc3` takes its operands in
/// memory. The parts `(a, b)` and `(c, d)` come from the two arguments: the
/// 32-bit or the 64-bit halves of each, or, for an `f80`, the argument and its
/// swap.
fn complex_function(operation: &str, part: &str) -> String {
    let (width, wide) = match part {
        "f32" => (32, false),
        "f64" => (64, false),
        _ => (80, true),
    };
    let mut body = String::new();
    if wide {
        body += &format!(
            "    %v6 = fp.from_bits %v0 : {part}\n    %v7 = fp.from_bits %v1 : {part}\n    \
             %v10 = fp.{operation}.real %v6, %v7, %v7, %v6 : {part}\n    \
             %v11 = fp.{operation}.imag %v6, %v7, %v7, %v6 : {part}\n    \
             %v12 = fp.to_bits %v10 : bits<128>\n    %v13 = fp.to_bits %v11 : bits<128>\n    \
             %v9 = xor.bits<128> %v12, %v13\n"
        );
    } else {
        let to = |base: u32, source: &str, shift: u32| {
            format!(
                "    %v{base} = const.bits<128> {shift}\n    %v{s} = lshr.bits<128> {source}, %v{base}\n    \
                 %v{t} = trunc.bits<{width}> %v{s}\n    %v{v} = fp.from_bits %v{t} : {part}\n",
                s = base + 1,
                t = base + 2,
                v = base + 3
            )
        };
        body += &to(20, "%v0", 0);
        body += &to(24, "%v0", width);
        body += &to(28, "%v1", 0);
        body += &to(32, "%v1", width);
        body += &format!(
            "    %v10 = fp.{operation}.real %v23, %v27, %v31, %v35 : {part}\n    \
             %v11 = fp.{operation}.imag %v23, %v27, %v31, %v35 : {part}\n    \
             %v12 = fp.to_bits %v10 : bits<{width}>\n    %v13 = fp.to_bits %v11 : bits<{width}>\n    \
             %v14 = zext.bits<128> %v12\n    %v15 = zext.bits<128> %v13\n    \
             %v9 = xor.bits<128> %v14, %v15\n"
        );
    }
    function(&body)
}

#[test]
fn the_two_interpreters_agree_on_the_complex_helpers_of_x86_64() {
    // The parts of the special-value grid: zeros, ones, infinities and NaNs.
    let table = |part: &str| -> Vec<u128> {
        match part {
            "f32" => [
                0u64,
                0x8000_0000,
                0x3f80_0000,
                0xbf80_0000,
                0x4040_0000,
                0x7f7f_ffff,
                0x7f80_0000,
                0xff80_0000,
                0x7fc0_0123,
                0x1,
            ]
            .into_iter()
            .map(u128::from)
            .collect(),
            "f64" => [
                0u64,
                0x8000_0000_0000_0000,
                0x3ff0_0000_0000_0000,
                0xbff0_0000_0000_0000,
                0x4008_0000_0000_0000,
                0x7fef_ffff_ffff_ffff,
                0x7ff0_0000_0000_0000,
                0xfff0_0000_0000_0000,
                0x7ff8_0000_0000_0123,
                0x1,
            ]
            .into_iter()
            .map(u128::from)
            .collect(),
            _ => OPERANDS.to_vec(),
        }
    };
    let mut rows = 0;
    for part in ["f32", "f64", "f80"] {
        for operation in ["cmul", "cdiv"] {
            let text = complex_function(operation, part);
            let module = parse_section9_module(text.as_bytes())
                .unwrap_or_else(|e| panic!("{part} {operation}: {e:?}\n{text}"));
            let lowered = lower_module_for(Target::LinuxX86_64, &module, &|_| false)
                .unwrap_or_else(|e| panic!("{part} {operation}: {e:?}"));
            let values = table(part);
            let halves = |a: u128, b: u128| {
                if part == "f80" {
                    (a, b)
                } else {
                    let width = if part == "f32" { 32 } else { 64 };
                    (a | (b << width), b | (a << width))
                }
            };
            for &a in &values {
                for &b in &values {
                    let (x, y) = halves(a, b);
                    let args = arguments(x, y);
                    let expected = reference(&module, &args)
                        .unwrap_or_else(|e| panic!("{part} {operation} {a:x} {b:x}: {e:?}"));
                    let observed = lane::observe_entry_for(
                        Target::LinuxX86_64,
                        &lowered,
                        "main",
                        &args,
                        &[EvoIRType::Bits(128)],
                        MirLimits::new(1_000_000),
                    )
                    .unwrap_or_else(|e| panic!("{part} {operation} {a:x} {b:x}: {e:?}"));
                    assert_eq!(
                        observed.returns[0].value(),
                        expected.return_values[0].value(),
                        "{part} {operation} {a:x} {b:x}"
                    );
                    rows += 1;
                }
            }
        }
    }
    assert!(rows > 900, "{rows}");
}
