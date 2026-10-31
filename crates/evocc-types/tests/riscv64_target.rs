//! The RISC-V64 Linux target identity and data layout of
//! `docs/design/riscv64-linux.md` Sections 3.1 and 3.2, which GCC 14 measured.

use evocc_types::{
    CanonicalType, FloatKind, IntRank, Isa, ObjectFormat, OperatingSystem, Qualifiers,
    TargetDataLayout, TargetPlatform, TypeInterner, TypeKind,
};

const TRIPLE: &str = "riscv64-unknown-linux-gnu";

fn layout() -> TargetDataLayout {
    TargetPlatform::parse(TRIPLE)
        .expect("the RISC-V64 triple is admitted")
        .layout()
}

fn scalar(types: &mut TypeInterner, kind: TypeKind) -> (u64, u32) {
    let id = types.intern(CanonicalType {
        kind,
        qualifiers: Qualifiers::default(),
    });
    let layout = layout().layout_of(types, id).expect("a scalar layout");
    (layout.size_bytes, layout.align_bytes)
}

#[test]
fn the_triple_names_an_elf_linux_target_of_its_own_isa() {
    let platform = TargetPlatform::parse(TRIPLE).unwrap();
    assert_eq!(platform, TargetPlatform::Riscv64UnknownLinuxGnu);
    assert_eq!(platform.isa(), Isa::Riscv64);
    assert_eq!(platform.operating_system(), OperatingSystem::Linux);
    assert_eq!(platform.object_format(), ObjectFormat::Elf);
    assert_eq!(platform.layout().platform(), platform);
    assert_eq!(platform.layout().isa(), Isa::Riscv64);
    assert_eq!(TargetPlatform::parse("riscv64-linux-gnu"), None);
}

#[test]
fn scalar_sizes_and_alignments_are_the_measured_lp64d_layout() {
    let mut types = TypeInterner::new();
    for (kind, expected) in [
        (TypeKind::Int(IntRank::Bool), (1, 1)),
        (TypeKind::Int(IntRank::Char), (1, 1)),
        (TypeKind::Int(IntRank::Short), (2, 2)),
        (TypeKind::Int(IntRank::Int), (4, 4)),
        (TypeKind::Int(IntRank::Long), (8, 8)),
        (TypeKind::Int(IntRank::LongLong), (8, 8)),
        (TypeKind::Float(FloatKind::F32), (4, 4)),
        (TypeKind::Float(FloatKind::F64), (8, 8)),
        (TypeKind::Float(FloatKind::F128), (16, 16)),
    ] {
        assert_eq!(scalar(&mut types, kind.clone()), expected, "{kind:?}");
    }
    let target = layout();
    assert_eq!(target.pointer_layout().size_bytes, 8);
    // `va_list` is one pointer, and `long double` is binary128.
    assert!(target.va_list_is_pointer());
    assert_eq!(
        (
            target.va_list_layout().size_bytes,
            target.va_list_layout().align_bytes
        ),
        (8, 8)
    );
    assert!(!target.long_double_is_binary64());
    assert_eq!(target.float_format(FloatKind::F128), FloatKind::F128);
}

#[test]
fn characters_and_calls_follow_the_riscv_psabi() {
    let target = layout();
    // Plain char is unsigned and wchar_t is a signed int.
    assert!(!target.plain_char_is_signed());
    assert_eq!(target.wide_character_rank(), IntRank::Int);
    assert_eq!(
        target.with_short_wchar(true).wide_character_rank(),
        IntRank::UShort
    );
    // Anonymous arguments take the integer registers like named ones, and a
    // narrow integer argument is extended by its type to 32 bits.
    assert!(!target.anonymous_arguments_on_stack());
    assert!(target.extends_narrow_call_integers());
    assert!(!target.sixteen_byte_atomics_are_lock_free());
    assert!(!target.provides_clang_atomic_builtins());
    assert!(!target.names_clang_extensions());
}

#[test]
fn the_evoir_layout_identity_differs_from_every_aarch64_layout() {
    let key = TargetPlatform::Riscv64UnknownLinuxGnu.evoir_layout_key();
    assert!(key.starts_with("riscv64-unknown-linux-gnu/evoir-layout-v1-"));
    assert!(key.ends_with('\n'));
    for other in [
        TargetPlatform::Aarch64UnknownLinuxGnu,
        TargetPlatform::Aarch64AppleDarwin,
    ] {
        assert_ne!(other.evoir_layout_key(), key);
        assert_ne!(other.layout(), layout());
    }
}

#[test]
fn riscv64_barriers_are_rvwmo_fences() {
    assert_eq!(Isa::Riscv64.memory_barrier(false), "fence rw,rw");
    assert_eq!(Isa::Riscv64.memory_barrier(true), "fence r,rw");
}
