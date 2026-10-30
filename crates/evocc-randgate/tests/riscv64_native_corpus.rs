//! The native corpus on RISC-V64 (`docs/design/riscv64-linux.md`, Section 6,
//! M2): seeds 0 to 255 of two generator configurations. The first has no
//! globals and at most two results, the population of the M1 exit. The second
//! is `GeneratorConfig::native_main()` itself, whose modules also take
//! globals, function addresses, memory copies, volatile accesses and
//! functions of three results. Every seed is emitted, assembled by GNU as and
//! by the LLVM assembler, and run under QEMU, and its exit status is the one
//! the EvoIR interpreter computes. No seed is skipped. Two more populations
//! add masked accesses and record calls to `native_main()`.

#[path = "../../evocc-mir/tests/support/riscv64_lane.rs"]
mod lane;

use evocc_mir::{compile_module_for, Target};
use evocc_randgate::{entry_arguments, generate_module, observe, GeneratorConfig, Observation};

const SEEDS: u64 = 256;

fn integer_population() -> GeneratorConfig {
    GeneratorConfig {
        max_globals: 0,
        max_results: 2,
        ..GeneratorConfig::native_main()
    }
}

/// Run every seed of one population and compare it with the interpreter.
fn population_agrees(name: &str, config: GeneratorConfig, assembler: &str) {
    if let Some(reason) = lane::unavailable() {
        println!("skipped={reason}");
        return;
    }
    let lane = lane::Lane::new(&format!("native-corpus-{name}-{assembler}"));
    let mut cases = Vec::new();
    for seed in 0..SEEDS {
        let module = generate_module(seed, config);
        let status = match observe(&module, &entry_arguments(&module, seed), 200_000) {
            Observation::Defined(run) => run.returns[0].raw_bits & 0xff,
            Observation::Undefined { code, .. } => panic!("seed {seed} is undefined: {code}"),
        };
        let text = compile_module_for(Target::LinuxRiscv64, &module, &|_| true)
            .unwrap_or_else(|stop| panic!("seed {seed}: {}: {}", stop.component(), stop.detail()));
        let unit = lane.write(&format!("seed{seed}.s"), &text);
        cases.push(lane::case(
            &format!("seed{seed}-{assembler}"),
            &[lane::unit(&unit, assembler, true)],
            &[],
            &format!("{{\"exit\": {status}}}"),
            10,
        ));
    }
    if let Err(output) = lane.run(&cases) {
        panic!("{}", lane::excerpt(&output, 20_000));
    }
}

#[test]
fn the_integer_population_agrees_with_the_interpreter_under_qemu_gnu() {
    population_agrees("integer", integer_population(), "gnu");
}

#[test]
fn the_integer_population_agrees_with_the_interpreter_under_qemu_llvm() {
    population_agrees("integer", integer_population(), "llvm");
}

#[test]
fn the_native_main_population_agrees_with_the_interpreter_under_qemu_gnu() {
    population_agrees("main", GeneratorConfig::native_main(), "gnu");
}

#[test]
fn the_native_main_population_agrees_with_the_interpreter_under_qemu_llvm() {
    population_agrees("main", GeneratorConfig::native_main(), "llvm");
}

#[test]
fn masked_accesses_agree_with_the_interpreter_under_qemu() {
    population_agrees(
        "masked",
        GeneratorConfig::native_main().with_masked_accesses(),
        "gnu",
    );
}

#[test]
fn record_calls_agree_with_the_interpreter_under_qemu_gnu() {
    population_agrees(
        "records",
        GeneratorConfig::native_main().with_record_calls(),
        "gnu",
    );
}

#[test]
fn record_calls_agree_with_the_interpreter_under_qemu_llvm() {
    population_agrees(
        "records",
        GeneratorConfig::native_main().with_record_calls(),
        "llvm",
    );
}
