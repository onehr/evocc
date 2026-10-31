//! The RISC-V64 Linux preprocessor profile: the GCC 14 macro list for
//! `-march=rv64gc -mabi=lp64d` (`docs/design/riscv64-linux.md` Section 3.5),
//! and `__has_builtin` answers for the builtins that the front end resolves.

use evocc_cpp::{FileId, Lexer, Preprocessor, TokenKind, TokenStream, TokenText};
use evocc_proof::sha256_hex;

const TRIPLE: &str = "riscv64-unknown-linux-gnu";
/// `riscv64-linux-gnu-gcc-14 -march=rv64gc -mabi=lp64d -dM -E -x c /dev/null`
/// in `evo-riscv64-probe:20261028`, sorted, with the `__STDC_VERSION__` of
/// the default language mode, as in the AArch64 Linux profile.
const PROFILE: &str = include_str!("../predefined/riscv64-unknown-linux-gnu.h");
const PROFILE_SHA256: &str = "5406e66817769e037d3426a5ed6f534d2b0001db4b7258e1fc83cdd710ef5ee5";
const BUILTINS: &str = include_str!("../predefined/riscv64-unknown-linux-gnu-has-builtin.txt");
const AARCH64_BUILTINS: &str = include_str!("../predefined/has-builtin.txt");

fn expand(source: &str) -> String {
    let mut preprocessor = Preprocessor::for_target(TRIPLE).expect("the RISC-V64 profile");
    let mut lexer = Lexer::new(FileId::new(1), source);
    let mut tokens = Vec::new();
    while let Some(token) = lexer.next() {
        assert_ne!(token.kind, TokenKind::Error);
        tokens.push(token);
    }
    let output = preprocessor
        .process(TokenStream::new(tokens), source)
        .into_vec();
    assert!(!preprocessor.has_errors(), "{:?}", preprocessor.errors());
    output
        .iter()
        .filter(|token| token.kind != TokenKind::Eof)
        .map(|token| match &token.text {
            TokenText::Decoded(text) | TokenText::RawBytes { escaped: text, .. } => text.clone(),
            TokenText::Borrowed => {
                source[token.span.byte_start as usize..token.span.byte_end as usize].to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn the_profile_is_the_sorted_gcc_14_list() {
    assert_eq!(sha256_hex(PROFILE.as_bytes()), PROFILE_SHA256);
    assert_eq!(PROFILE.lines().count(), 365);
    let mut sorted: Vec<&str> = PROFILE.lines().collect();
    sorted.sort_unstable();
    assert_eq!(sorted, PROFILE.lines().collect::<Vec<_>>());
    let preprocessor = Preprocessor::for_target(TRIPLE).unwrap();
    for line in PROFILE.lines() {
        let name = line
            .strip_prefix("#define ")
            .and_then(|rest| rest.split([' ', '(']).next())
            .expect("a definition");
        assert!(preprocessor.macros().contains(name), "missing {name}");
    }
}

#[test]
fn the_isa_and_abi_macros_name_rv64gc_and_lp64d() {
    assert_eq!(
        expand(concat!(
            "__riscv __riscv_xlen __riscv_flen __riscv_float_abi_double ",
            "__riscv_cmodel_medany __riscv_mul __riscv_div __riscv_atomic ",
            "__CHAR_UNSIGNED__ __WCHAR_TYPE__ __WCHAR_MAX__ __SIZEOF_LONG_DOUBLE__ ",
            "__LDBL_MANT_DIG__ __SIZEOF_INT128__ __LP64__ __linux__ __ELF__\n"
        )),
        "1 64 64 1 1 1 1 1 1 int 0x7fffffff 16 113 16 1 1 1"
    );
    // No AArch64 or Apple macro leaks into the profile.
    assert_eq!(
        expand(
            "__aarch64__ __ARM_ARCH __ARM_SIZEOF_WCHAR_T __APPLE__ __riscv_vector __riscv_zbb\n"
        ),
        "__aarch64__ __ARM_ARCH __ARM_SIZEOF_WCHAR_T __APPLE__ __riscv_vector __riscv_zbb"
    );
}

#[test]
fn feature_queries_answer_only_for_builtins_that_the_front_end_resolves() {
    // GCC 14 reports the last three as available; EvoCC implements none.
    assert_eq!(
        expand(concat!(
            "__has_builtin(__builtin_clz) __has_builtin(__builtin_bswap64) ",
            "__has_builtin(__builtin_expect) __has_builtin(__builtin_thread_pointer) ",
            "__has_builtin(__builtin_riscv_frflags) __has_builtin(__builtin_riscv_pause)\n"
        )),
        "1 1 1 0 0 0"
    );
    assert_eq!(
        expand("__has_builtin(__builtin_aarch64_absdi) __has_builtin(__c11_atomic_load)\n"),
        "0 0"
    );
    // The table is the AArch64 Linux table without the AArch64 intrinsics.
    let expected: String = AARCH64_BUILTINS
        .lines()
        .filter(|name| !name.starts_with("__builtin_aarch64_"))
        .map(|name| format!("{name}\n"))
        .collect();
    assert_eq!(BUILTINS, expected);
}

#[test]
fn the_profile_is_selected_by_its_triple_only() {
    assert!(Preprocessor::for_target(TRIPLE).is_ok());
    for unlisted in ["riscv64-linux-gnu", "riscv64", "riscv32-unknown-linux-gnu"] {
        assert!(Preprocessor::for_target(unlisted).is_err(), "{unlisted}");
    }
}
