//! The `sysv=` key of a record mark (EvoIR Section 9.3): the eightbyte classes
//! that x86-64 passes a record by. A mark carries one key, and `lp64d=` is the
//! key of RISC-V64.

use evocc_evoir::{parse_section9_module, render_module, validate_module, ParamMark, RecordShape};
use evocc_types::{SysvClass, SysvClasses};

fn declaration(mark: &str) -> String {
    format!(
        "declare @host(ptr<generic>{mark}, mem<all>, world) -> (mem<all>, world) cc = target_default\n"
    )
}

fn shape(size: u64, align: u32, classes: SysvClasses) -> RecordShape {
    RecordShape {
        sysv: Some(classes),
        ..RecordShape::new(size, align)
    }
}

#[test]
fn a_mark_names_its_classes_and_round_trips() {
    use SysvClass::{Integer, NoClass, Sse};
    for (text, expected) in [
        (
            " byval(8, 8, sysv=integer)",
            ParamMark::ByVal(shape(8, 8, SysvClasses::One(Integer))),
        ),
        (
            " byval(16, 8, sysv=sse.integer)",
            ParamMark::ByVal(shape(16, 8, SysvClasses::Two(Sse, Integer))),
        ),
        (
            " byval(12, 4, sysv=sse.sse)",
            ParamMark::ByVal(shape(12, 4, SysvClasses::Two(Sse, Sse))),
        ),
        (
            " byval(16, 16, sysv=integer.none)",
            ParamMark::ByVal(shape(16, 16, SysvClasses::Two(Integer, NoClass))),
        ),
        (
            " sret(40, 8, sysv=memory)",
            ParamMark::Sret(shape(40, 8, SysvClasses::Memory)),
        ),
        (
            " byval(0, 1, sysv=empty)",
            ParamMark::ByVal(shape(0, 1, SysvClasses::Empty)),
        ),
        (
            " sret(16, 16, sysv=x87)",
            ParamMark::Sret(shape(16, 16, SysvClasses::X87)),
        ),
        (
            " byval(32, 16, sysv=cx87)",
            ParamMark::ByVal(shape(32, 16, SysvClasses::ComplexX87)),
        ),
    ] {
        let module = parse_section9_module(declaration(text).as_bytes()).unwrap();
        validate_module(&module).unwrap();
        assert_eq!(module.declares[0].param_marks[0], expected, "{text}");
        assert_eq!(render_module(&module), declaration(text), "{text}");
    }
}

#[test]
fn an_x87_class_names_its_size() {
    // `x87` is a record of 16 bytes and `cx87` a `_Complex long double`.
    for mark in [" byval(16, 1, sysv=x87)", " sret(32, 16, sysv=cx87)"] {
        let module = parse_section9_module(declaration(mark).as_bytes()).unwrap();
        validate_module(&module).unwrap();
    }
    for mark in [
        " byval(8, 8, sysv=x87)",
        " byval(32, 16, sysv=x87)",
        " byval(16, 16, sysv=cx87)",
        " byval(16, 16, sysv=x87.x87)",
    ] {
        let rejected = match parse_section9_module(declaration(mark).as_bytes()) {
            Err(_) => true,
            Ok(module) => validate_module(&module).is_err(),
        };
        assert!(rejected, "{mark} must not validate");
    }
}

#[test]
fn a_mark_carries_one_key() {
    for mark in [
        " byval(8, 8, sysv=sse)",
        " byval(8, 8, hfa=1xf64)",
        " byval(8, 8, hva=1xvec<2, bits<32>>)",
        " byval(8, 8, lp64d=f64@0)",
    ] {
        let module = parse_section9_module(declaration(mark).as_bytes()).unwrap();
        validate_module(&module).unwrap();
    }
    for mark in [
        " byval(8, 8, sysv=sse, lp64d=f64@0)",
        " byval(8, 8, hfa=1xf64, sysv=sse)",
        " byval(8, 8, hva=1xvec<2, bits<32>>, sysv=sse)",
        " byval(8, 8, sysv=sse, sysv=sse)",
        " byval(8, 8, lp64d=f64@0, sysv=sse)",
    ] {
        assert!(
            parse_section9_module(declaration(mark).as_bytes()).is_err(),
            "{mark} must not parse"
        );
    }
}

#[test]
fn text_that_is_no_class_list_is_refused() {
    for mark in [
        // The classes must fit the size.
        " byval(8, 8, sysv=integer.sse)",
        " byval(16, 8, sysv=integer)",
        " byval(8, 8, sysv=empty)",
        " byval(0, 1, sysv=memory)",
        // Padding only is no class.
        " byval(8, 8, sysv=none)",
        " byval(16, 8, sysv=none.none)",
        // Malformed spellings.
        " byval(8, 8, sysv=)",
        " byval(8, 8, sysv=INTEGER)",
        " byval(8, 8, sysv=x87)",
        " byval(16, 8, sysv=integer.)",
        " byval(16, 8, sysv=.sse)",
        " byval(16, 8, sysv=integer.sse.integer)",
        " byval(16, 8, sysv=integer sse)",
    ] {
        assert!(
            parse_section9_module(declaration(mark).as_bytes()).is_err(),
            "{mark} must not parse"
        );
    }
}
