use evocc_cpp::{FileId, Lexer, Preprocessor, TokenKind, TokenStream};

fn check(source: &str) -> Preprocessor {
    let mut preprocessor = Preprocessor::for_target("x86_64-unknown-linux-gnu").unwrap();
    let mut lexer = Lexer::new(FileId::new(1), source);
    let mut tokens = Vec::new();
    while let Some(token) = lexer.next() {
        assert_ne!(token.kind, TokenKind::Error);
        tokens.push(token);
    }
    preprocessor.process(TokenStream::new(tokens), source);
    assert!(!preprocessor.has_errors(), "{:?}", preprocessor.errors());
    preprocessor
}

#[test]
fn macro_profile_has_sysv_storage_and_signed_characters() {
    check(
        "\
#if !__x86_64__ || !__amd64__ || !__linux__ || !_LP64
#error target
#endif
#if __SIZEOF_POINTER__ != 8 || __SIZEOF_LONG__ != 8 || __SIZEOF_LONG_DOUBLE__ != 16
#error sizes
#endif
#if __LDBL_MANT_DIG__ != 64 || __LDBL_MAX_EXP__ != 16384 || __SIZEOF_FLOAT80__ != 16
#error x87 storage
#endif
#if __WCHAR_MIN__ >= 0 || __WCHAR_MAX__ != 2147483647 || __SIZEOF_WCHAR_T__ != 4
#error wchar
#endif
#if __PIC__ != 2 || __PIE__ != 2 || !__SSE_MATH__ || !__SSE2_MATH__
#error code model
#endif
#if '\\xff' >= 0 || L'\\xffffffff' >= 0
#error signed character evaluation
#endif
",
    );
}

#[test]
fn feature_queries_do_not_advertise_unavailable_intrinsics() {
    let profile = check(
        "\
#if __has_builtin(__builtin_aarch64_clz) || __has_builtin(__builtin_aarch64_ashlv2di)
#error arm builtin
#endif
#if __has_builtin(__builtin_ia32_rdtsc) || __has_builtin(__builtin_ia32_addps)
#error x86 intrinsic
#endif
#if !__has_builtin(__builtin_clz) || !__has_builtin(__builtin_memcpy)
#error generic builtin
#endif
",
    );
    for name in [
        "__SSE__",
        "__SSE2__",
        "__MMX__",
        "__FXSR__",
        "__MMX_WITH_SSE__",
        "__SEG_FS",
        "__SEG_GS",
        "__ATOMIC_HLE_ACQUIRE",
        "__ATOMIC_HLE_RELEASE",
        "__GCC_ASM_FLAG_OUTPUTS__",
        "__aarch64__",
        "__ARM_NEON",
        "__CHAR_UNSIGNED__",
        "__GCC_HAVE_SYNC_COMPARE_AND_SWAP_16",
    ] {
        assert!(!profile.macros().contains(name), "{name}");
    }
}
