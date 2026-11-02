use evocc_chir::{CHirDecl, InitAction};
use evocc_common::{Arena, FileId};
use evocc_lex::Lexer;
use evocc_parser::Parser;
use evocc_types::TargetDataLayout;

fn check(source: &str, expected: Option<&str>) {
    let arena = Arena::default();
    let file = FileId::new(10_260);
    let mut lexer = Lexer::new(file, source);
    let tokens = std::iter::from_fn(|| lexer.next()).collect();
    let mut parser = Parser::new(tokens, file, source);
    parser.set_target_layout(TargetDataLayout::x86_64_unknown_linux_gnu());
    let _ = parser.parse_translation_unit_in(&arena);
    assert_eq!(
        parser
            .diagnostic()
            .filter(|_| parser.had_error())
            .map(|d| d.code),
        expected,
        "{source}: {:?}",
        parser.diagnostic()
    );
    assert_eq!(parser.had_error(), expected.is_some(), "{source}");
}

#[test]
fn storage_types_addresses_and_unevaluated_values_are_admitted() {
    for source in [
        "long double x; _Complex long double z; long double *p = &x;",
        "_Static_assert(sizeof(long double)==16, \"size\"); _Static_assert(_Alignof(long double)==16, \"align\");",
        "_Static_assert(sizeof(_Complex long double)==32, \"complex\");",
        "struct S { char c; long double x; }; _Static_assert(sizeof(struct S)==32, \"record\");",
        "long double x; unsigned long f(void) { return sizeof(x + 1.L); }",
        "long double f(long double); unsigned long g(void) { return sizeof(f(1.L)); }",
        "long double f(long double); long double (*p)(long double) = f;",
        "long double *p = &(long double){0};",
        "int f(void) { return __builtin_constant_p((int)1.L); }",
        "unsigned long f(void) { return sizeof((long double){1.L}); }",
        "_Static_assert(sizeof((long double){1.L})==16, \"unevaluated\");",
        "long double x[3]; long double *f(int i) { return &x[i]; }",
        "struct S { long double x; }; long double *f(struct S *s) { return &s->x; }",
        "union U { long double x; char bytes[16]; }; void f(union U *a, union U *b) { *a = *b; }",
        "void *memcpy(void *, const void *, unsigned long); void f(long double *a, long double *b) { memcpy(a,b,sizeof(*a)); }",
    ] {
        check(source, None);
    }
}

#[test]
fn zero_initializers_have_no_floating_value_action() {
    let source = "long double a = 0, b = 0.L, c = {}; _Complex long double z = 0;";
    let arena = Arena::default();
    let file = FileId::new(10_261);
    let mut lexer = Lexer::new(file, source);
    let mut parser = Parser::new(std::iter::from_fn(|| lexer.next()).collect(), file, source);
    parser.set_target_layout(TargetDataLayout::x86_64_unknown_linux_gnu());
    let unit = parser.parse_translation_unit_in(&arena);
    assert!(!parser.had_error(), "{:?}", parser.diagnostic());
    let mut count = 0;
    for declaration in unit.iter() {
        if let CHirDecl::Object(object) = declaration {
            assert!(matches!(
                object.initializer.as_ref().unwrap().plan.actions(),
                [InitAction::ZeroScalar { .. }]
            ));
            count += 1;
        }
    }
    assert_eq!(count, 4);
    check(
        "void f(void) { long double x = 0; _Complex long double z = {}; }",
        None,
    );
    check("struct S { long double x; }; struct S s = {0};", None);
}

#[test]
fn arithmetic_conversions_and_comparisons_are_named_refusals() {
    for source in [
        "long double x; void f(void) { x; }",
        "long double x; void f(void) { x + 1; }",
        "long double x; int f(void) { return x < 1; }",
        "long double x; int f(void) { return (int)x; }",
        "void f(void) { (long double)1; }",
        "long double x; void f(void) { x = 0; }",
        "long double x; void f(void) { ++x; }",
        "_Complex long double x; void f(void) { x; }",
        "long double x; int f(void) { return __builtin_isfinite(x); }",
        "void f(void) { __builtin_infl(); }",
        "void f(void) { __builtin_nanl(\"\"); }",
        "int f(void) { return (int)1.L; }",
        "int x = (int)1.L;",
        "static const int a=2; int x=(int)1.L + a;",
        "_Complex long double x; void f(void) { __real__ x = 0; }",
        "void f(void) { __builtin_complex(0.L, 0.L); }",
    ] {
        check(source, Some("E2970"));
    }
}

#[test]
fn a_long_double_literal_that_a_cast_narrows_is_a_constant_of_the_narrower_type() {
    // GCC's <float.h> spells DBL_EPSILON, DBL_MAX, DBL_MIN and DBL_TRUE_MIN as
    // ((double)2.2e-16L), so a program that reads one holds no long double value.
    for source in [
        "double f(void) { return (double)2.22044604925031308084726333618164062e-16L; }",
        "double d = (double)1.79769313486231570814527423731704357e+308L;",
        "float f(void) { return (float)1.5L; }",
        "double f(void) { return ((double)4.94065645841246544176568792868221372e-324L) * 2; }",
        "double g(double); double f(void) { return g((double)2.22507385850720138309023271733240406e-308L); }",
    ] {
        check(source, None);
    }
    // The long double value itself and its other conversions stay refused.
    for source in [
        "long double f(void) { return 1.5L; }",
        "long double f(void) { return (long double)1.5L; }",
        "long double x; double f(void) { return (double)x; }",
        "int f(void) { return (int)1.5L; }",
        "double f(void) { return 1.5L + 1.0; }",
    ] {
        check(source, Some("E2970"));
    }
}

#[test]
fn nonzero_initializers_and_nested_stores_are_refused() {
    for source in [
        "long double x = 1;",
        "long double x = 1.L;",
        "long double x = -0.L;",
        "void f(void) { long double x = 1; }",
        "struct S { long double x; }; struct S s = {1};",
        "void f(void) { struct S { long double x; } s = {1}; }",
        "_Complex long double z = 1;",
        "long double x[2] = {0, 1};",
        "struct S { long double x; }; void f(void) { (struct S){1}; }",
        "void f(void) { &(long double){1}; }",
    ] {
        check(source, Some("E2970"));
    }
}

#[test]
fn the_c_testsuite_program_that_needs_x87_values_is_refused_by_name() {
    // tests/single-exec/00204.c starts with records of this shape. Its first
    // initializer needs a long double value, so the program is refused with
    // E2970 and no code is emitted.
    for source in [
        "struct hfa31 { long double a; } hfa31 = { 31.1 };",
        "struct hfa32 { long double a, b; } hfa32 = { 32.1, 32.2 };",
        "struct hfa34 { long double a, b, c, d; } hfa34 = { 34.1, 34.2, 34.3, 34.4 };",
    ] {
        check(source, Some("E2970"));
    }
}

#[test]
fn function_arguments_results_and_varargs_are_refused() {
    for source in [
        "void f(long double x) {}",
        "int f(x) long double x; { return 0; }",
        "long double f(void) { return 0; }",
        "void g(long double); void f(void) { g(0); }",
        "void f(void (*g)(long double)) { g(0); }",
        "long double g(void); void f(void) { g(); }",
        "void g(int, ...); long double x; void f(void) { g(0,x); }",
        "void f(__builtin_va_list a) { __builtin_va_arg(a, long double); }",
        "void f(__builtin_va_list a) { __builtin_va_arg(a, _Complex long double); }",
        "_Complex long double f(void) { return 0; }",
    ] {
        check(source, Some("E2970"));
    }
}

#[test]
fn unreferenced_private_bodies_do_not_restrict_headers() {
    check("static inline long double f(long double x) { return x + 1.L; } int main(void) { return 0; }", None);
    check(
        "static inline void f(void) { long double x = 1.L; } int main(void) { return 0; }",
        None,
    );
    check("static inline long double f(long double x) { return x + 1.L; } int main(void) { return (int)f(0); }", Some("E2970"));
}

#[test]
fn translation_time_value_operations_are_refused() {
    for source in [
        "_Static_assert((int)1.L == 1, \"value\");",
        "enum { N = (int)1.L };",
        "int a[(int)1.L];",
        "int f(void) { int a[(int)1.L]; return sizeof(a); }",
    ] {
        check(source, Some("E2970"));
    }
}
