//! The `f80` value of EvoIR (3.13.7): the x87 double-extended format. It is
//! 80 bits wide; a scalar access reads and writes 10 bytes of a 16-byte object;
//! its bit pattern travels in a `bits<128>`; and an interpreter computes with
//! canonical encodings only.

use evocc_evoir::{
    interpret_module_with_fp_environment, parse_section9_module, render_module, InterpreterError,
    InterpreterLimits, RuntimeValue,
};
use evocc_types::{
    floating::{FpEnvironment, FpStatus},
    EvoIRType, Region, TargetDataLayout,
};

const MODULE: &str = "\
func @add(%arg0: f80, %arg1: f80, %arg2: mem<all>, %arg3: world) -> (f80, mem<all>, world) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: f80, %v1: f80, %v2: mem<all>, %v3: world):
    %v4 = fp.add %v0, %v1 : f80
    ret %v4, %v2, %v3
}

func @less(%arg0: f80, %arg1: f80, %arg2: mem<all>, %arg3: world) -> (bits<32>, mem<all>, world) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: f80, %v1: f80, %v2: mem<all>, %v3: world):
    %v4 = fp.olt %v0, %v1 : bits<1>
    %v5 = zext.bits<32> %v4
    ret %v5, %v2, %v3
}

func @pattern(%arg0: f80, %arg1: mem<all>, %arg2: world) -> (bits<128>, mem<all>, world) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: f80, %v1: mem<all>, %v2: world):
    %v3 = fp.to_bits %v0 : bits<128>
    ret %v3, %v1, %v2
}

func @rebuild(%arg0: bits<128>, %arg1: mem<all>, %arg2: world) -> (f80, mem<all>, world) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: bits<128>, %v1: mem<all>, %v2: world):
    %v3 = fp.from_bits %v0 : f80
    ret %v3, %v1, %v2
}

func @flip(%arg0: f80, %arg1: mem<all>, %arg2: world) -> (f80, mem<all>, world) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: f80, %v1: mem<all>, %v2: world):
    %v3 = fp.neg %v0 : f80
    ret %v3, %v1, %v2
}

func @narrow(%arg0: f80, %arg1: mem<all>, %arg2: world) -> (f64, mem<all>, world) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: f80, %v1: mem<all>, %v2: world):
    %v3 = fp.convert %v0 : f64
    ret %v3, %v1, %v2
}

func @widen(%arg0: f64, %arg1: mem<all>, %arg2: world) -> (f80, mem<all>, world) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: f64, %v1: mem<all>, %v2: world):
    %v3 = fp.convert %v0 : f80
    ret %v3, %v1, %v2
}

func @from_integer(%arg0: bits<64>, %arg1: mem<all>, %arg2: world) -> (f80, mem<all>, world) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: bits<64>, %v1: mem<all>, %v2: world):
    %v3 = fp.from_unsigned %v0 : f80
    ret %v3, %v1, %v2
}

func @through_memory(%arg0: f80, %arg1: mem<all>, %arg2: world) -> (f80, mem<all>, world) cc = target_default
    effects { reads={all}, writes={all}, volatile=false, atomic=false, io=false, fenv=false, may_trap=true, may_unwind=false }
{
^entry(%v0: f80, %v1: mem<all>, %v2: world):
    (%v3, %v4, %v5) = alloca %v1, %v2 [origin=1, size=16, align=16]
    %v6 = access_in_bounds %v4, %v3 [size=10, align=16]
    (%v7, %v8) = store %v6, %v5, %v3, %v0
    %v9 = access_in_bounds %v7, %v3 [size=10, align=16]
    (%v10, %v11, %v12) = load %v9, %v8, %v3 : f80
    ret %v10, %v11, %v12
}
";

const ONE: u128 = 0x3fff8000000000000000;
const TWO: u128 = 0x40008000000000000000;
const THREE: u128 = 0x4000c000000000000000;

fn run(
    function: &str,
    arguments: &[(EvoIRType, u128)],
) -> Result<(u128, FpStatus), InterpreterError> {
    let module = parse_section9_module(MODULE.as_bytes()).unwrap();
    let mut args = arguments
        .iter()
        .map(|(ty, bits)| RuntimeValue::wide(ty.clone(), *bits))
        .collect::<Vec<_>>();
    args.push(RuntimeValue::new(EvoIRType::Mem(Region::All), 0));
    args.push(RuntimeValue::new(EvoIRType::World, 0));
    let result = interpret_module_with_fp_environment(
        &module,
        function,
        &args,
        &TargetDataLayout::x86_64_unknown_linux_gnu(),
        InterpreterLimits::new(200),
        FpEnvironment::default(),
    )?;
    Ok((
        result.return_values[0].value(),
        result.world.fp_environment().flags,
    ))
}

fn f80(bits: u128) -> (EvoIRType, u128) {
    (EvoIRType::F80, bits)
}

#[test]
fn the_text_of_a_value_round_trips() {
    let module = parse_section9_module(MODULE.as_bytes()).unwrap();
    assert_eq!(render_module(&module), MODULE);
    let constant = MODULE.replace(
        "%v4 = fp.add %v0, %v1 : f80",
        "%v7 = const.f80 0x3fff8000000000000000\n    %v4 = fp.add %v0, %v7 : f80",
    );
    let module = parse_section9_module(constant.as_bytes()).unwrap();
    assert!(render_module(&module).contains("const.f80 0x3fff8000000000000000"));
    // The constant has 80 bits at most.
    assert!(parse_section9_module(
        constant
            .replace("0x3fff8000000000000000", "0x13fff8000000000000000")
            .as_bytes()
    )
    .is_err());
}

#[test]
fn arithmetic_comparison_and_conversion_follow_the_x87() {
    assert_eq!(run("add", &[f80(ONE), f80(TWO)]).unwrap().0, THREE);
    assert_eq!(run("less", &[f80(ONE), f80(TWO)]).unwrap().0, 1);
    assert_eq!(run("less", &[f80(TWO), f80(ONE)]).unwrap().0, 0);
    // 1/3 does not exist in the format; a float widens exactly.
    assert_eq!(
        run("widen", &[(EvoIRType::F64, 0x3ff8000000000000)])
            .unwrap()
            .0,
        0x3fffc000000000000000
    );
    assert_eq!(run("narrow", &[f80(THREE)]).unwrap().0, 0x4008000000000000);
    // An integer of 64 bits is exact.
    assert_eq!(
        run(
            "from_integer",
            &[(EvoIRType::Bits(64), u128::from(u64::MAX))]
        )
        .unwrap()
        .0,
        0x403effffffffffffffff
    );
    // The default NaN of the x87 is negative; infinity minus infinity.
    let infinity = 0x7fff8000000000000000;
    let negative_infinity = 0xffff8000000000000000;
    let (nan, status) = run("add", &[f80(infinity), f80(negative_infinity)]).unwrap();
    assert_eq!(nan, 0xffffc000000000000000);
    assert_eq!(
        status,
        FpStatus::NONE,
        "a fixed operation carries no status"
    );
}

#[test]
fn the_pattern_of_a_value_travels_in_128_bits_and_a_load_keeps_every_bit() {
    let signaling = 0x7fff8000000000000001;
    assert_eq!(run("pattern", &[f80(signaling)]).unwrap().0, signaling);
    // `from_bits` reads the low 80 bits.
    assert_eq!(
        run(
            "rebuild",
            &[(EvoIRType::Bits(128), (0xabcd << 80) | signaling)]
        )
        .unwrap()
        .0,
        signaling
    );
    // A store writes ten bytes and a load reads them, a signaling NaN included.
    assert_eq!(
        run("through_memory", &[f80(signaling)]).unwrap().0,
        signaling
    );
    // The sign flip does not quiet a signaling NaN.
    assert_eq!(
        run("flip", &[f80(signaling)]).unwrap().0,
        signaling | (1 << 79)
    );
}

#[test]
fn an_encoding_that_the_hardware_refuses_is_not_computed() {
    for pattern in [
        0x3fff0000000000000000, // an unnormal
        0x00008000000000000001, // a pseudo-denormal
        0x7fff0000000000000000, // a pseudo-infinity
        0x7fff0000000000000001, // a pseudo-NaN
    ] {
        for function in ["add", "less"] {
            let error = run(function, &[f80(pattern), f80(ONE)]).unwrap_err();
            assert_eq!(error.code(), "E3007", "{function} {pattern:x}");
            assert_eq!(error.message(), "x87-operand-not-computed");
        }
        assert!(run("narrow", &[f80(pattern)]).is_err());
        // Moving the bits is no computation.
        assert_eq!(run("pattern", &[f80(pattern)]).unwrap().0, pattern);
        assert_eq!(run("through_memory", &[f80(pattern)]).unwrap().0, pattern);
    }
}
