//! The reservation table of a module (EvoIR 10.1.18) as a set of registers that
//! allocation never assigns (M6b).

use evocc_mir::reserved::reserved_registers;
use evocc_mir::Target;

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn an_assigned_register_is_reserved() {
    assert_eq!(
        reserved_registers(Target::Linux, &names(&["x28", "x19"])),
        Ok(1 << 28 | 1 << 19)
    );
    assert_eq!(
        reserved_registers(Target::Darwin, &names(&["x28", "x9"])),
        Ok(1 << 28 | 1 << 9)
    );
    assert_eq!(
        reserved_registers(Target::LinuxX86_64, &names(&["r15", "rbx", "r12"])),
        Ok(1 << 15 | 1 << 3 | 1 << 12)
    );
    assert_eq!(
        reserved_registers(Target::LinuxRiscv64, &names(&["s11", "s1"])),
        Ok(1 << 27 | 1 << 9)
    );
    assert_eq!(reserved_registers(Target::Linux, &[]), Ok(0));
}

/// A register that allocation never assigns needs no reservation. A name that
/// no `asm` binding takes (`x16`, `x18`, `sp`) is no entry of a module.
#[test]
fn a_register_that_allocation_never_assigns_sets_no_bit() {
    assert_eq!(reserved_registers(Target::Linux, &names(&["x30"])), Ok(0));
    assert_eq!(
        reserved_registers(Target::LinuxRiscv64, &names(&["ra"])),
        Ok(0)
    );
    for (target, name) in [
        (Target::Linux, "x16"),
        (Target::Linux, "x18"),
        (Target::Linux, "sp"),
        (Target::LinuxX86_64, "r10"),
        (Target::LinuxX86_64, "rsp"),
        (Target::LinuxRiscv64, "s0"),
    ] {
        assert!(
            reserved_registers(target, &names(&[name])).is_err(),
            "{target:?} {name}"
        );
    }
}

#[test]
fn an_argument_or_a_result_register_cannot_be_reserved() {
    for (target, name) in [
        (Target::Linux, "x0"),
        (Target::Linux, "x7"),
        (Target::Darwin, "x1"),
        (Target::LinuxX86_64, "rdi"),
        (Target::LinuxX86_64, "rax"),
        (Target::LinuxRiscv64, "a0"),
        (Target::LinuxRiscv64, "a7"),
    ] {
        let error = reserved_registers(target, &names(&[name])).unwrap_err();
        assert!(error.contains(name), "{target:?} {name}: {error}");
    }
    assert!(reserved_registers(Target::Linux, &names(&["v8"])).is_err());
}
