//! The M1 seed population on RISC-V64 (`docs/design/riscv64-linux.md`,
//! Section 6): seeds 0 to 255 of the native corpus with no globals and at
//! most two results. Each seed that M1 admits runs under QEMU with the exit
//! status the EvoIR interpreter computes, from GNU as and LLVM objects; each
//! other seed stops with named refusals of three forms and nothing else. The
//! groups are listed, so a change of the population fails the test.

#[path = "../../evocc-mir/tests/support/riscv64_lane.rs"]
mod lane;

use std::collections::BTreeSet;

use evocc_mir::{compile_module_for, NativeStop, Target};
use evocc_randgate::{entry_arguments, generate_module, observe, GeneratorConfig, Observation};

fn config() -> GeneratorConfig {
    GeneratorConfig {
        max_globals: 0,
        max_results: 2,
        ..GeneratorConfig::native_main()
    }
}

/// The seeds M1 emits.
const EMITTED: [u64; 54] = [
    12, 13, 14, 17, 19, 20, 22, 25, 26, 27, 28, 36, 47, 52, 58, 66, 78, 81, 82, 86, 88, 89, 97,
    102, 103, 108, 114, 117, 122, 123, 124, 125, 136, 142, 146, 152, 155, 186, 187, 209, 212, 213,
    215, 219, 225, 226, 229, 231, 238, 239, 241, 247, 251, 253,
];

/// The seeds with a function address, which design milestone M2 admits.
const FUNCTION_ADDRESSES: [u64; 131] = [
    0, 2, 3, 5, 6, 9, 10, 11, 15, 16, 24, 31, 32, 33, 35, 38, 40, 42, 43, 46, 48, 49, 51, 53, 56,
    57, 59, 61, 62, 63, 64, 65, 67, 68, 73, 74, 75, 76, 77, 79, 83, 84, 85, 87, 90, 91, 92, 94, 95,
    96, 100, 101, 104, 105, 106, 107, 109, 110, 113, 115, 118, 119, 127, 129, 130, 131, 134, 135,
    137, 144, 147, 148, 149, 150, 151, 153, 156, 157, 158, 159, 160, 162, 163, 164, 166, 167, 168,
    169, 171, 172, 173, 175, 176, 177, 178, 180, 183, 184, 188, 190, 191, 194, 196, 197, 198, 200,
    204, 205, 206, 210, 211, 216, 217, 220, 222, 223, 224, 227, 233, 235, 236, 240, 242, 243, 244,
    245, 248, 250, 252, 254, 255,
];

/// The seeds with a memory copy (M2).
const MEMORY_COPIES: [u64; 144] = [
    2, 4, 5, 6, 7, 8, 10, 11, 15, 18, 21, 23, 24, 30, 31, 32, 35, 37, 38, 39, 41, 42, 44, 45, 46,
    48, 50, 55, 56, 57, 62, 68, 69, 70, 71, 72, 74, 75, 76, 77, 79, 80, 83, 84, 85, 87, 91, 93, 94,
    98, 101, 106, 109, 110, 111, 112, 116, 119, 120, 126, 128, 131, 132, 135, 137, 138, 139, 140,
    143, 145, 147, 149, 151, 154, 156, 157, 158, 159, 160, 161, 162, 163, 164, 165, 167, 168, 170,
    171, 172, 173, 174, 175, 177, 178, 179, 180, 181, 182, 183, 184, 185, 189, 190, 191, 192, 193,
    194, 195, 200, 201, 202, 203, 204, 205, 206, 207, 208, 210, 214, 216, 217, 218, 220, 221, 223,
    224, 227, 230, 232, 233, 234, 235, 236, 240, 242, 243, 244, 245, 246, 249, 250, 252, 254, 255,
];

/// The seeds with a volatile access (M2).
const VOLATILE_ACCESSES: [u64; 87] = [
    1, 4, 5, 9, 10, 11, 18, 23, 29, 34, 35, 41, 42, 48, 49, 51, 54, 56, 59, 60, 62, 63, 65, 75, 76,
    79, 84, 90, 91, 94, 99, 106, 109, 110, 113, 119, 120, 121, 128, 129, 131, 133, 135, 138, 141,
    143, 148, 149, 151, 160, 162, 163, 166, 169, 170, 171, 173, 175, 176, 177, 178, 180, 182, 183,
    190, 191, 192, 199, 201, 205, 206, 207, 210, 217, 220, 224, 227, 228, 230, 233, 237, 240, 243,
    245, 249, 250, 252,
];

/// The refusal detail of each refused form.
const FORMS: [(&str, &[u64]); 3] = [
    (
        "outside RISC-V64 M1: function addresses (design milestone M2)",
        &FUNCTION_ADDRESSES,
    ),
    (
        "outside RISC-V64 M1: memory copies (design milestone M2)",
        &MEMORY_COPIES,
    ),
    (
        "outside RISC-V64 M1: volatile accesses (design milestone M2)",
        &VOLATILE_ACCESSES,
    ),
];

#[test]
fn each_seed_is_emitted_or_refused_by_its_listed_forms() {
    for seed in 0..256_u64 {
        let module = generate_module(seed, config());
        match compile_module_for(Target::LinuxRiscv64, &module, &|_| true) {
            Ok(_) => assert!(EMITTED.contains(&seed), "seed {seed} is emitted"),
            Err(NativeStop::Lowering(refusals)) => {
                assert!(!EMITTED.contains(&seed), "seed {seed} is refused");
                let found: BTreeSet<&str> = refusals
                    .iter()
                    .map(|refusal| {
                        assert_eq!(refusal.code, "E4009", "seed {seed}: {refusal:?}");
                        refusal.detail.as_str()
                    })
                    .collect();
                let listed: BTreeSet<&str> = FORMS
                    .iter()
                    .filter(|(_, seeds)| seeds.contains(&seed))
                    .map(|(detail, _)| *detail)
                    .collect();
                assert_eq!(found, listed, "seed {seed}");
            }
            Err(stop) => panic!("seed {seed}: {}: {}", stop.component(), stop.detail()),
        }
    }
}

#[test]
fn every_emitted_seed_agrees_with_the_interpreter_under_qemu() {
    if let Some(reason) = lane::unavailable() {
        println!("skipped={reason}");
        return;
    }
    let lane = lane::Lane::new("native-corpus");
    let mut cases = Vec::new();
    for seed in EMITTED {
        let module = generate_module(seed, config());
        let status = match observe(&module, &entry_arguments(&module, seed), 200_000) {
            Observation::Defined(run) => run.returns[0].raw_bits & 0xff,
            Observation::Undefined { code, .. } => panic!("seed {seed} is undefined: {code}"),
        };
        let text = compile_module_for(Target::LinuxRiscv64, &module, &|_| true)
            .unwrap_or_else(|stop| panic!("seed {seed}: {}", stop.detail()));
        let unit = lane.write(&format!("seed{seed}.s"), &text);
        for assembler in ["gnu", "llvm"] {
            cases.push(lane::case(
                &format!("seed{seed}-{assembler}"),
                &[lane::unit(&unit, assembler, true)],
                &[],
                &format!("{{\"exit\": {status}}}"),
                10,
            ));
        }
    }
    if let Err(output) = lane.run(&cases) {
        panic!("{}", lane::excerpt(&output, 20_000));
    }
}
