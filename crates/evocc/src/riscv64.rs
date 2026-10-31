//! The command-line options of the RISC-V64 Linux target: RV64GC with the
//! LP64D convention and PC-relative medany code
//! (`docs/design/riscv64-linux.md`, Sections 3.1 and 3.7).

use evocc_mir::isa::riscv64::expansions::{MABI, MARCH};

use super::RISCV64_TARGET;

/// The code model of the emitted PC-relative code.
const CODE_MODEL: &str = "medany";

/// Options whose EvoCC meaning is AArch64 code generation.
const AARCH64_OPTIONS: &[&str] = &[
    "-mgeneral-regs-only",
    "-mno-general-regs-only",
    "-mstrict-align",
    "-mno-strict-align",
    "-ffixed-x18",
];
const AARCH64_PREFIXES: &[&str] = &[
    "-mbranch-protection=",
    "-mstack-protector-guard",
    "--frame-opt=",
    "--isel-opt=",
    "--regalloc-opt=",
];

/// Whether `args` names the RISC-V64 target with `--target`.
pub(crate) fn named(args: &[String]) -> bool {
    args.iter().enumerate().any(|(index, arg)| {
        arg.strip_prefix("--target=") == Some(RISCV64_TARGET)
            || (arg == "--target"
                && args.get(index + 1).map(String::as_str) == Some(RISCV64_TARGET))
    })
}

/// Admit one option of a RISC-V64 compilation. The admitted ISA, ABI and code
/// model options are `Ok(true)`; another value of them, and an AArch64 option,
/// is an error under every warning level; every other option is `Ok(false)`.
pub(crate) fn admit(arg: &str) -> Result<bool, String> {
    let refuse = |reason: String| Err(format!("option `{arg}` {reason}"));
    if let Some(isa) = arg.strip_prefix("-march=") {
        if isa == MARCH {
            return Ok(true);
        }
        return refuse(format!(
            "selects an instruction set that this compiler does not target; {RISCV64_TARGET} uses -march={MARCH}"
        ));
    }
    if let Some(abi) = arg.strip_prefix("-mabi=") {
        if abi == MABI {
            return Ok(true);
        }
        return refuse(format!(
            "changes the ABI, which this compiler cannot honor; {RISCV64_TARGET} uses -mabi={MABI}"
        ));
    }
    if let Some(model) = arg.strip_prefix("-mcmodel=") {
        if model == CODE_MODEL {
            return Ok(true);
        }
        return refuse(format!(
            "is not supported for {RISCV64_TARGET}, whose code is PC-relative -mcmodel={CODE_MODEL} code"
        ));
    }
    // The compiler emits no debug information, and an object without it must
    // not pass for one with it. The development interface refuses the option;
    // the cc command line warns that it has no effect (`options.rs`).
    if matches!(arg, "-g" | "-gdwarf-4") {
        return refuse("requests debug information, which RISC-V64 M3 does not emit".to_owned());
    }
    if AARCH64_OPTIONS.contains(&arg)
        || AARCH64_PREFIXES
            .iter()
            .any(|prefix| arg.starts_with(prefix))
    {
        return refuse(format!(
            "configures AArch64 code generation and is not supported for {RISCV64_TARGET}"
        ));
    }
    Ok(false)
}
