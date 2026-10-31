//! The RISC-V64 `__has_builtin` table lists exactly the builtins that the
//! front end resolves for the RISC-V64 layout. The AArch64 target intrinsics
//! resolve only for AArch64, as GCC 14 for RV64GC declares none of them.

use evocc_common::{Arena, FileId};
use evocc_lex::Lexer;
use evocc_parser::Parser;
use evocc_types::{Isa, TargetDataLayout, TargetPlatform};

const TABLE: &str =
    include_str!("../../evocc-cpp/predefined/riscv64-unknown-linux-gnu-has-builtin.txt");

fn resolves(name: &str, layout: TargetDataLayout) -> bool {
    let source = format!("int probe(void) {{ return sizeof {name}; }}\n");
    let mut lexer = Lexer::new(FileId::new(1), &source);
    let mut tokens = Vec::new();
    while let Some(token) = lexer.next() {
        tokens.push(token);
    }
    let arena = Arena::default();
    let mut parser = Parser::new(tokens, FileId::new(1), &source);
    parser.set_target_layout(layout);
    parser.enable_lints();
    parser.parse_translation_unit_in(&arena);
    // E2949 is an undeclared `__builtin_` name; lint 2 an implicit declaration.
    !parser
        .diagnostics()
        .iter()
        .any(|diagnostic| matches!(diagnostic.code, "E2949" | "E2001"))
        && !parser
            .lint_findings()
            .iter()
            .any(|finding| finding.lint == 2)
}

#[test]
fn the_riscv64_table_lists_exactly_the_builtins_resolved_there() {
    let names = evocc_parser::builtins::names_for(Isa::Riscv64);
    let expected: String = names.iter().map(|name| format!("{name}\n")).collect();
    assert!(
        TABLE == expected,
        "crates/evocc-cpp/predefined/riscv64-unknown-linux-gnu-has-builtin.txt must be exactly:\n{expected}"
    );
    assert!(names
        .iter()
        .all(|name| !name.starts_with("__builtin_aarch64_")));
    assert_eq!(
        evocc_parser::builtins::names_for(Isa::Aarch64),
        evocc_parser::builtins::names()
    );
}

#[test]
fn each_listed_builtin_resolves_for_riscv64_and_no_aarch64_intrinsic_does() {
    let riscv64 = TargetPlatform::Riscv64UnknownLinuxGnu.layout();
    for name in evocc_parser::builtins::names_for(Isa::Riscv64) {
        if name != "__builtin_va_list" {
            assert!(resolves(&name, riscv64), "{name}");
        }
    }
    let intrinsic = "__builtin_aarch64_ashlv16qi";
    assert!(evocc_parser::builtins::names()
        .iter()
        .any(|name| name.as_str() == intrinsic));
    assert!(resolves(
        intrinsic,
        TargetDataLayout::aarch64_unknown_linux_gnu()
    ));
    assert!(!resolves(intrinsic, riscv64));
}
