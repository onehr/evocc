use evocc_common::{Arena, FileId};
use evocc_evoir::{parse_section9_module, render_module, validate_module, Module};
use evocc_lex::Lexer;
use evocc_parser::Parser;
use evocc_types::{ParamMark, TargetDataLayout};

fn lower(source: &str, target: TargetDataLayout) -> Module {
    let arena = Arena::default();
    let file = FileId::new(802);
    let mut lexer = Lexer::new(file, source);
    let mut tokens = Vec::new();
    while let Some(token) = lexer.next() {
        tokens.push(token);
    }
    let mut parser = Parser::new(tokens, file, source);
    parser.set_target_layout(target);
    let unit = parser.parse_translation_unit_in(&arena);
    assert!(!parser.had_error(), "{:?}: {source}", parser.diagnostic());
    let module = evocc_lower::lower_unit(&unit, &target).unwrap();
    validate_module(&module).unwrap();
    module
}

#[test]
fn record_marks_keep_eightbyte_classes_padding_and_memory() {
    for (declaration, size, alignment, classes) in [
        ("struct { char a; }", 1, 1, "integer"),
        ("struct { long a; long b; }", 16, 8, "integer.integer"),
        ("struct { float a; float b; }", 8, 4, "sse"),
        ("struct { float a[3]; }", 12, 4, "sse.sse"),
        ("struct { double a; long b; }", 16, 8, "sse.integer"),
        ("struct { long a; double b; }", 16, 8, "integer.sse"),
        ("union { double a; long b; }", 8, 8, "integer"),
        (
            "struct { struct { float a[2]; } nested; long b; }",
            16,
            8,
            "sse.integer",
        ),
        (
            "struct { int a; } __attribute__((aligned(16)))",
            16,
            16,
            "integer.none",
        ),
        ("struct { long a[3]; }", 24, 8, "memory"),
        (
            "struct __attribute__((packed)) { char a; long b; }",
            9,
            1,
            "memory",
        ),
        // The psABI classes X87 and X87UP of a whole record (GCC 14 measured):
        // `%st(0)` as a result, memory as an argument.
        ("struct { long double a; }", 16, 16, "x87"),
        ("struct { long double a[1]; }", 16, 16, "x87"),
        ("struct { struct { long double x; } n; }", 16, 16, "x87"),
        ("union { long double x; }", 16, 16, "x87"),
        ("union { long double x; long double y; }", 16, 16, "x87"),
        ("struct __attribute__((packed)) { long double x; }", 16, 1, "x87"),
        ("struct { long double x; struct { } e; }", 16, 16, "x87"),
        ("struct { struct { } e; long double x; char z[0]; }", 16, 16, "x87"),
        // Every other mix with an x87 eightbyte is memory.
        ("struct { long double a; int i; }", 32, 16, "memory"),
        ("struct { long double a; long double b; }", 32, 16, "memory"),
        ("union { long double x; double y; }", 16, 16, "memory"),
        ("union { long double x; long y; }", 16, 16, "memory"),
        ("union { long double x; float y[2]; }", 16, 16, "memory"),
        ("union { long double x; char c; }", 16, 16, "memory"),
        ("union { long double x; _Complex long double z; }", 32, 16, "memory"),
        ("struct { long double x; } __attribute__((aligned(32)))", 32, 32, "memory"),
        (
            "struct __attribute__((packed)) { long double x; char c; }",
            17,
            1,
            "memory",
        ),
        ("struct { _Complex long double z; }", 32, 16, "memory"),
        ("struct { unsigned a:3; unsigned b:5; }", 4, 4, "integer"),
        ("struct { unsigned :0; }", 0, 1, "empty"),
        ("struct { unsigned :3; }", 1, 1, "integer"),
        ("union { unsigned :0; }", 0, 1, "empty"),
        ("union { unsigned :3; }", 1, 1, "integer"),
        ("union { unsigned a:3; }", 4, 4, "integer"),
        (
            "union __attribute__((packed)) { unsigned a:3; }",
            1,
            1,
            "integer",
        ),
        (
            "struct { char a; unsigned :3 __attribute__((aligned(16))); char b; }",
            18,
            1,
            "memory",
        ),
        (
            "struct { char a; unsigned b:3 __attribute__((aligned(16))); char c; }",
            32,
            16,
            "memory",
        ),
        ("struct { long a; char tail[]; }", 8, 8, "integer"),
        ("struct { double a; unsigned :0; }", 8, 8, "sse"),
        // GCC 14 ignores an unnamed zero-width bit-field in a struct. In a
        // union it makes the first eightbyte of the union INTEGER; Clang 19
        // ignores it there too.
        ("struct { float a; int :0; }", 4, 4, "sse"),
        ("union { float a; int :0; }", 4, 4, "integer"),
        ("union { double a; int :0; }", 8, 8, "integer"),
        ("union { double a[2]; long long :0; }", 16, 8, "integer.sse"),
        ("union { float a[3]; char :0; }", 12, 4, "integer.sse"),
        (
            "struct { double a; union { float f; int :0; } u; }",
            16,
            8,
            "sse.integer",
        ),
        (
            "struct { union { float f; int :0; } u; float g; }",
            8,
            4,
            "integer",
        ),
        (
            "struct __attribute__((packed)) { char a; unsigned b:3; }",
            2,
            1,
            "integer",
        ),
        ("struct { }", 0, 1, "empty"),
        // GCC 14 checks the alignment of a scalar only, and a bit-field imposes
        // none: an unaligned union or struct around one stays in registers.
        (
            "struct __attribute__((packed)) { char a; _Bool b; union { unsigned f : 7; char g; } c[1]; short d; }",
            8,
            1,
            "integer",
        ),
        (
            "struct __attribute__((packed)) { char a; struct { int f : 7; char g; } n; }",
            5,
            1,
            "integer",
        ),
        (
            "struct __attribute__((packed)) { char a; union { int f; char g; } c[1]; }",
            5,
            1,
            "memory",
        ),
    ] {
        let source = format!("typedef {declaration} S; S echo(S a) {{ return a; }}");
        let module = lower(&source, TargetDataLayout::x86_64_unknown_linux_gnu());
        let text = render_module(&module);
        assert!(
            text.contains(&format!("byval({size}, {alignment}, sysv={classes})")),
            "{source}\n{text}"
        );
        assert!(
            text.contains(&format!("sret({size}, {alignment}, sysv={classes})")),
            "{source}\n{text}"
        );
        assert!(!text.contains("hfa=") && !text.contains("hva="));
        let parsed = parse_section9_module(text.as_bytes()).unwrap();
        assert_eq!(render_module(&parsed), text);
        assert_eq!(
            parsed.functions[0].param_marks,
            module.functions[0].param_marks
        );
    }
}

#[test]
fn a_bare_complex_long_double_is_cx87_and_the_other_complex_types_are_sse() {
    for (ty, size, alignment, classes) in [
        ("_Complex long double", 32, 16, "cx87"),
        ("_Complex double", 16, 8, "sse.sse"),
        ("_Complex float", 8, 4, "sse"),
    ] {
        let source = format!("typedef {ty} S; S echo(S a) {{ return a; }}");
        let module = lower(&source, TargetDataLayout::x86_64_unknown_linux_gnu());
        let text = render_module(&module);
        for kind in ["byval", "sret"] {
            assert!(
                text.contains(&format!("{kind}({size}, {alignment}, sysv={classes})")),
                "{source}\n{text}"
            );
        }
        let parsed = parse_section9_module(text.as_bytes()).unwrap();
        assert_eq!(render_module(&parsed), text);
    }
}

#[test]
fn record_marks_survive_indirect_variadic_calls_and_va_arg() {
    let source = r#"
        struct S { long a; double b; };
        extern struct S external(struct S, ...);
        typedef struct S (*F)(struct S, ...);
        struct S invoke(F fn, struct S a) { return fn(a, a); }
        struct S direct(struct S a) { return external(a, a); }
        struct S next(int count, ...) {
            __builtin_va_list ap;
            __builtin_va_start(ap, count);
            struct S a = __builtin_va_arg(ap, struct S);
            __builtin_va_end(ap);
            return a;
        }
    "#;
    let module = lower(source, TargetDataLayout::x86_64_unknown_linux_gnu());
    let text = render_module(&module);
    assert!(text.contains("declare @external"));
    assert!(text.contains("fnptr<"));
    assert!(module
        .functions
        .iter()
        .flat_map(|f| &f.blocks)
        .flat_map(|b| &b.insts)
        .any(|i| matches!(i, evocc_evoir::Inst::IndirectCall { .. })));
    assert!(text.contains("va_arg.byval"));
    for line in text.lines().filter(|line| line.contains("byval")) {
        assert!(line.contains("sysv=integer.sse"), "{line}");
    }
    let parsed = parse_section9_module(text.as_bytes()).unwrap();
    assert_eq!(render_module(&parsed), text);
}

#[test]
fn reduced_typedef_alignment_does_not_make_an_unaligned_member_register_passed() {
    for base in ["double", "long", "int"] {
        let source = format!("typedef {base} T __attribute__((aligned(1))); struct S {{ char a; T b; }}; struct S echo(struct S a) {{ return a; }}");
        let module = lower(&source, TargetDataLayout::x86_64_unknown_linux_gnu());
        let text = render_module(&module);
        assert!(text.contains("sysv=memory"), "{source}\n{text}");
    }
}

#[test]
fn arm_record_marks_do_not_gain_a_sysv_class() {
    let source = "struct S { double a; double b; }; struct S echo(struct S a) { return a; }";
    for target in [
        TargetDataLayout::aarch64_unknown_linux_gnu(),
        TargetDataLayout::aarch64_apple_darwin(),
    ] {
        let module = lower(source, target);
        let text = render_module(&module);
        assert!(text.contains("hfa=2xf64"));
        assert!(!text.contains("sysv="));
        assert!(module.functions[0]
            .param_marks
            .iter()
            .any(|m| matches!(m, ParamMark::ByVal(_))));
    }
}

#[test]
fn malformed_sysv_marks_do_not_parse() {
    let module = lower(
        "struct S { long a; }; struct S echo(struct S a) { return a; }",
        TargetDataLayout::x86_64_unknown_linux_gnu(),
    );
    let text = render_module(&module);
    assert!(text.contains("sysv=integer"));
    for malformed in [
        "empty",
        "none",
        "integer.integer",
        "sse.sse.sse",
        "x87",
        "integer, hfa=1xf64",
    ] {
        let changed = text.replace("sysv=integer", &format!("sysv={malformed}"));
        assert!(
            parse_section9_module(changed.as_bytes()).is_err(),
            "{malformed}"
        );
    }
}

#[test]
fn grammar_names_the_record_classes_and_excludes_combined_marks() {
    let spec = include_str!("../../../spec/evoir.md");
    let grammar = spec
        .split_once("### 9.3 Grammar\n")
        .unwrap()
        .1
        .split_once("#### 9.3.1 Canonical Shapes")
        .unwrap()
        .0;
    assert!(grammar.contains("[hva_mark | hfa_mark | sysv_mark | lp64d_mark | abi_mark]"));
    assert!(grammar.contains(
        "sysv_mark       := \", sysv=\" (\"empty\" | \"memory\" | \"x87\" | \"cx87\" | sysv_class [\".\" sysv_class])"
    ));
    assert!(grammar.contains("sysv_class      := \"none\" | \"integer\" | \"sse\""));
}
