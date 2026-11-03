//! The `lp64d=` key of a record mark (EvoIR Section 9.3, revision 3.1.0): the
//! one or two scalars that RISC-V LP64D passes in floating-point registers.

use evocc_evoir::{
    parse_section9_module, render_module, validate_module, ParamMark, RecordShape, VariadicOp,
};
use evocc_types::{Lp64dPiece, Lp64dPieces};

fn declaration(mark: &str) -> String {
    format!(
        "declare @host(ptr<generic>{mark}, mem<all>, world) -> (mem<all>, world) cc = target_default\n"
    )
}

fn pieces(list: &[(u32, bool, u8)]) -> Lp64dPieces {
    let list: Vec<_> = list
        .iter()
        .map(|&(offset, float, bits)| Lp64dPiece {
            offset,
            float,
            bits,
        })
        .collect();
    Lp64dPieces::new(&list).unwrap()
}

fn mark_of(text: &str) -> ParamMark {
    let module = parse_section9_module(declaration(text).as_bytes()).unwrap();
    validate_module(&module).unwrap();
    module.declares[0].param_marks[0]
}

#[test]
fn a_mark_names_its_pieces_and_round_trips() {
    for (text, expected) in [
        (
            " byval(16, 8, lp64d=f64@0+i64@8)",
            ParamMark::ByVal(RecordShape {
                lp64d: Some(pieces(&[(0, true, 64), (8, false, 64)])),
                ..RecordShape::new(16, 8)
            }),
        ),
        (
            " byval(8, 4, lp64d=f32@0+f32@4)",
            ParamMark::ByVal(RecordShape {
                lp64d: Some(pieces(&[(0, true, 32), (4, true, 32)])),
                ..RecordShape::new(8, 4)
            }),
        ),
        (
            " sret(4, 4, lp64d=f32@0)",
            ParamMark::Sret(RecordShape {
                lp64d: Some(pieces(&[(0, true, 32)])),
                ..RecordShape::new(4, 4)
            }),
        ),
        (
            " byval(8, 2, lp64d=f16@0+i32@4)",
            ParamMark::ByVal(RecordShape {
                lp64d: Some(pieces(&[(0, true, 16), (4, false, 32)])),
                ..RecordShape::new(8, 2)
            }),
        ),
        (
            " byval(9, 1, lp64d=i8@0+f64@1)",
            ParamMark::ByVal(RecordShape {
                lp64d: Some(pieces(&[(0, false, 8), (1, true, 64)])),
                ..RecordShape::new(9, 1)
            }),
        ),
    ] {
        assert_eq!(mark_of(text), expected, "{text}");
        let module = parse_section9_module(declaration(text).as_bytes()).unwrap();
        assert_eq!(render_module(&module), declaration(text));
    }
}

#[test]
fn a_function_pointer_type_keeps_the_pieces() {
    let text = "declare @take(fnptr<(ptr<generic> byval(8, 4, lp64d=f32@0+f32@4), mem<all>, world)->(mem<all>, world)>, mem<all>, world) -> (mem<all>, world) cc = target_default\n";
    let module = parse_section9_module(text.as_bytes()).unwrap();
    validate_module(&module).unwrap();
    assert_eq!(render_module(&module), text);
}

#[test]
fn a_variadic_record_access_keeps_the_pieces() {
    let text = "\
func @record(%arg0: ptr<generic>, %arg1: mem<all>, %arg2: world) -> (mem<all>, world) cc = target_default
    effects { reads={all}, writes={all}, volatile=false, atomic=false, io=false, fenv=false, may_trap=true, may_unwind=false }
{
^entry(%v0: ptr<generic>, %v1: mem<all>, %v2: world):
    (%v3, %v4) = va_arg.byval %v0, %v1, %v2, %v0 [size=8, align=4, lp64d=f32@0+f32@4]
    ret %v3, %v4
}
";
    let module = parse_section9_module(text.as_bytes()).unwrap();
    let shape = module.functions[0]
        .blocks
        .iter()
        .flat_map(|block| &block.insts)
        .find_map(|inst| match inst {
            evocc_evoir::Inst::VaAccess(access) => match &access.op {
                VariadicOp::ArgRecord { shape, .. } => Some(*shape),
                _ => None,
            },
            _ => None,
        })
        .unwrap();
    assert_eq!(
        shape.lp64d,
        Some(pieces(&[(0, true, 32), (4, true, 32)])),
        "the pieces survive the attribute list"
    );
    assert_eq!(render_module(&module), text);
}

#[test]
fn text_that_is_no_pieces_list_is_refused() {
    for mark in [
        // A float of eight bits has no register.
        " byval(1, 1, lp64d=f8@0)",
        // No float, so the integer convention applies and no key is spelled.
        " byval(16, 8, lp64d=i64@0+i64@8)",
        // Overlapping, unordered, beyond the record, and too many.
        " byval(8, 4, lp64d=f32@0+f32@0)",
        " byval(8, 4, lp64d=f32@4+f32@0)",
        " byval(8, 4, lp64d=f32@0+f32@8)",
        " byval(12, 4, lp64d=f32@0+f32@4+f32@8)",
        // Malformed spellings.
        " byval(8, 4, lp64d=)",
        " byval(8, 4, lp64d=f32@0+)",
        " byval(8, 4, lp64d=f32)",
        " byval(8, 4, lp64d=x32@0)",
        " byval(8, 4, lp64d=f032@0)",
        " byval(8, 4, lp64d=f32@00)",
        " byval(8, 4, lp64d=f32@-1)",
        " byval(8, 4, lp64d=F32@0)",
        " byval(8, 4, lp64d=f32@0 + f32@4)",
        // A record is a vector aggregate, a homogeneous float aggregate or an
        // LP64D record, and a key follows the size and the alignment.
        " byval(8, 4, hfa=2xf32, lp64d=f32@0+f32@4)",
        " byval(8, 4, lp64d=f32@0+f32@4, hfa=2xf32)",
        " byval(8, 4, lp64d=f32@0, lp64d=f32@4)",
    ] {
        assert!(
            parse_section9_module(declaration(mark).as_bytes()).is_err(),
            "{mark} must not parse"
        );
    }
}
