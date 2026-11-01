//! The x86-64 glibc runtime of `<fenv.h>`: its rounding modes, exception bits
//! and `fenv_t`. Every constant below is the value of `/usr/include/x86_64-linux-gnu/bits/fenv.h`
//! in the sealed amd64 image.

use evocc_memory::{
    AccessLayout, FenvRuntime, InitialState, LibraryValue, MemoryConfig, MemoryLimits, MemoryState,
    WorldLimits, WorldState,
};
use evocc_types::{
    floating::{FpEnvironment, FpRounding, FpStatus},
    TargetDataLayout,
};

const X86: FenvRuntime = FenvRuntime::X86_64Glibc;

fn states() -> (MemoryState, WorldState) {
    (
        MemoryState::new(
            MemoryConfig::for_target(
                &TargetDataLayout::x86_64_unknown_linux_gnu(),
                MemoryLimits {
                    max_objects: 8,
                    max_object_bytes: 64,
                    max_total_bytes: 128,
                },
            )
            .unwrap(),
        )
        .unwrap(),
        WorldState::new(WorldLimits {
            max_volatile_events: 0,
        }),
    )
}

fn call(
    memory: &MemoryState,
    world: &WorldState,
    name: &str,
    arguments: &[LibraryValue],
) -> (MemoryState, WorldState, u64) {
    let (memory, world, result) = memory
        .call_library_with_world(world, X86, name, arguments)
        .unwrap();
    let LibraryValue::Integer(result) = result else {
        panic!("{name} returned a pointer")
    };
    (memory, world, result)
}

#[test]
fn the_runtime_follows_the_instruction_set() {
    assert_eq!(FenvRuntime::for_isa(evocc_types::Isa::X86_64), X86);
    assert_eq!(
        FenvRuntime::for_isa(evocc_types::Isa::Aarch64),
        FenvRuntime::Aarch64Glibc
    );
}

#[test]
fn the_rounding_modes_are_the_x87_control_word_bits() {
    let (memory, mut world) = states();
    for (spelled, rounding) in [
        (0, FpRounding::NearestEven),
        (0x400, FpRounding::Downward),
        (0x800, FpRounding::Upward),
        (0xc00, FpRounding::TowardZero),
    ] {
        let (_, next, result) = call(
            &memory,
            &world,
            "fesetround",
            &[LibraryValue::Integer(spelled)],
        );
        assert_eq!(result, 0);
        assert_eq!(next.fp_environment().rounding, rounding);
        let (_, _, got) = call(&memory, &next, "fegetround", &[]);
        assert_eq!(got, spelled);
        world = next;
    }
    // The AArch64 spellings name no mode.
    for aarch64 in [0x400000, 0x800000, 0xc00000] {
        let (_, same, result) = call(
            &memory,
            &world,
            "fesetround",
            &[LibraryValue::Integer(aarch64)],
        );
        assert_eq!(result, 1);
        assert_eq!(
            same.fp_environment().rounding,
            world.fp_environment().rounding
        );
    }
}

#[test]
fn the_exception_bits_skip_the_denormal_bit() {
    let (memory, world) = states();
    let all = 0x3d;
    let (_, raised, _) = call(
        &memory,
        &world,
        "feraiseexcept",
        &[LibraryValue::Integer(0x01 | 0x04)],
    );
    assert_eq!(
        raised.fp_environment().flags,
        FpStatus::INVALID.union(FpStatus::DIV_BY_ZERO)
    );
    let (_, _, tested) = call(
        &memory,
        &raised,
        "fetestexcept",
        &[LibraryValue::Integer(all)],
    );
    assert_eq!(tested, 0x05);
    // The denormal bit is no C exception.
    let (_, _, tested) = call(
        &memory,
        &raised,
        "fetestexcept",
        &[LibraryValue::Integer(0x02)],
    );
    assert_eq!(tested, 0);
    // glibc raises overflow and underflow by an operation that is inexact.
    let (_, overflow, _) = call(
        &memory,
        &world,
        "feraiseexcept",
        &[LibraryValue::Integer(0x08)],
    );
    let (_, _, tested) = call(
        &memory,
        &overflow,
        "fetestexcept",
        &[LibraryValue::Integer(all)],
    );
    assert_eq!(tested, 0x08 | 0x20);
    let (_, cleared, _) = call(
        &memory,
        &overflow,
        "feclearexcept",
        &[LibraryValue::Integer(0x08)],
    );
    assert_eq!(cleared.fp_environment().flags, FpStatus::INEXACT);
}

#[test]
fn fenv_t_holds_the_control_word_the_status_word_and_mxcsr() {
    let (memory, world) = states();
    let (memory, address) = memory
        .allocate_static(1, AccessLayout::new(32, 4), InitialState::Uninitialized)
        .unwrap();
    let environment = FpEnvironment {
        rounding: FpRounding::Upward,
        flags: FpStatus::OVERFLOW.union(FpStatus::INEXACT),
    };
    let world = world.with_fp_environment(environment);
    let (stored, _, _) = call(
        &memory,
        &world,
        "fegetenv",
        &[LibraryValue::Pointer(address)],
    );
    let word = |at: i64, bytes: u32| {
        stored
            .load_integer(
                address.checked_offset(at).unwrap(),
                AccessLayout::new(u64::from(bytes), bytes),
            )
            .unwrap()
    };
    assert_eq!(word(0, 2), 0x37f | 0x800);
    assert_eq!(word(4, 2), 0x08 | 0x20);
    assert_eq!(word(28, 4), 0x1f80 | 0x4000 | 0x08 | 0x20);
    // `fesetenv` restores both from the image.
    let (_, restored, _) = call(
        &stored,
        &WorldState::new(WorldLimits {
            max_volatile_events: 0,
        }),
        "fesetenv",
        &[LibraryValue::Pointer(address)],
    );
    assert_eq!(restored.fp_environment(), environment);
    // The two rounding fields must agree.
    let forged = stored
        .store_integer(
            address.checked_offset(28).unwrap(),
            AccessLayout::new(4, 4),
            0x1f80,
        )
        .unwrap();
    let error = forged
        .call_library_with_world(&world, X86, "fesetenv", &[LibraryValue::Pointer(address)])
        .unwrap_err();
    assert_eq!(error.runtime_diagnostic().unwrap().code, "E3064");
}
