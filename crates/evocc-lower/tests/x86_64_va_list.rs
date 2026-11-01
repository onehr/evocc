//! `__builtin_va_list` on x86-64 is `struct __va_list_tag[1]` (psABI 3.5.7):
//! 24 bytes at alignment 8, an array that decays to a pointer when it is
//! passed, and a parameter of the type is that pointer. A function that takes a
//! `va_list` therefore shares the list of its caller, as `vsnprintf` expects.

use evocc_common::{Arena, FileId};
use evocc_evoir::{render_module, validate_module, Module};
use evocc_lex::Lexer;
use evocc_parser::Parser;
use evocc_types::TargetDataLayout;

fn lower(source: &str, target: TargetDataLayout) -> Module {
    let arena = Arena::default();
    let file = FileId::new(803);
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

const SOURCE: &str = r#"
typedef __builtin_va_list va_list;
unsigned long size(void) { return sizeof(va_list); }
unsigned long align(void) { return _Alignof(va_list); }
int vsum(int n, va_list ap) {
    int s = 0;
    while (n--) s += __builtin_va_arg(ap, int);
    return s;
}
int sum(int n, ...) {
    va_list ap;
    __builtin_va_start(ap, n);
    int r = vsum(n, ap);
    __builtin_va_end(ap);
    return r;
}
int twice(int n, ...) {
    va_list ap, bp;
    __builtin_va_start(ap, n);
    __builtin_va_copy(bp, ap);
    int r = vsum(n, ap) + vsum(n, bp);
    __builtin_va_end(ap);
    __builtin_va_end(bp);
    return r;
}
"#;

fn function<'a>(text: &'a str, name: &str) -> &'a str {
    text.lines()
        .find(|line| line.starts_with(&format!("func @{name}(")))
        .unwrap_or_else(|| panic!("{name}\n{text}"))
}

#[test]
fn the_list_is_an_array_of_one_tag_that_decays_to_a_pointer() {
    let text = render_module(&lower(SOURCE, TargetDataLayout::x86_64_unknown_linux_gnu()));
    assert!(text.contains("const.bits<64> 24"), "{text}");
    assert!(text.contains("const.bits<64> 8"), "{text}");
    // The parameter is a pointer, not a record passed by value.
    let vsum = function(&text, "vsum");
    assert!(vsum.contains("%arg1: ptr<generic>,"), "{vsum}");
    assert!(!text.contains("byval"), "{text}");
    // `va_copy` copies the 24 bytes of one list into the other.
    assert!(text.contains("[size=24, align=8]"), "{text}");
}

/// A list that is a record on AArch64 Linux and an eight-byte pointer on the
/// two other targets crosses a call as an object of its size, as before.
#[test]
fn the_other_targets_keep_their_list() {
    for (target, size) in [
        (TargetDataLayout::aarch64_unknown_linux_gnu(), 32),
        (TargetDataLayout::aarch64_apple_darwin(), 8),
        (TargetDataLayout::riscv64_unknown_linux_gnu(), 8),
    ] {
        let text = render_module(&lower(SOURCE, target));
        assert!(
            text.contains(&format!("const.bits<64> {size}")),
            "{size}\n{text}"
        );
        let vsum = function(&text, "vsum");
        assert!(
            vsum.contains(&format!("%arg1: ptr<generic> byval({size}, 8)")),
            "{vsum}"
        );
    }
}
