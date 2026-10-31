use std::fmt::Write as _;
use std::process::Command;

use evocc_mir::{compile_module_for, Target};
use evocc_randgate::{entry_arguments, generate_module, observe, GeneratorConfig, Observation};

#[test]
fn native_main_population_agrees_with_the_interpreter() {
    let mut programs = Vec::new();
    let mut refusals = Vec::new();
    for seed in 0x4E41_5400_0001..0x4E41_5400_0101 {
        let module = generate_module(
            seed,
            GeneratorConfig {
                max_results: 2,
                ..GeneratorConfig::native_main()
            },
        );
        let Observation::Defined(run) = observe(&module, &entry_arguments(&module, seed), 200_000)
        else {
            panic!("seed {seed}: interpreter did not define an execution");
        };
        match compile_module_for(Target::LinuxX86_64, &module, &|_| true) {
            Ok(output) => programs.push((seed, run.returns[0].raw_bits & 255, output)),
            Err(error) => refusals.push(format!("seed {seed}: {error:?}")),
        }
    }
    assert!(refusals.is_empty(), "{}", refusals.join("\n"));
    assert_eq!(programs.len(), 256);
    let directory = std::env::temp_dir().join(format!("evocc-x86-corpus-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap();
    let mut expected = String::new();
    for (seed, value, assembly) in programs {
        std::fs::write(directory.join(format!("{seed}.s")), assembly).unwrap();
        writeln!(expected, "{seed} {value}").unwrap();
    }
    std::fs::write(directory.join("expected.txt"), expected).unwrap();
    let output = Command::new("/usr/local/bin/container")
        .args([
            "run",
            "--rm",
            "--platform",
            "linux/amd64",
            "--network",
            "none",
            "--cpus",
            "2",
            "--memory",
            "2G",
            "-v",
        ])
        .arg(format!("{}:/work", directory.display()))
        .args([
            "-w",
            "/work",
            "evo-nexlab-amd64:sealed",
            "python3",
            "-c",
            r#"
from pathlib import Path
import subprocess

count = 0
for line in Path('expected.txt').read_text().splitlines():
    seed, expected = map(int, line.split())
    for link in ('-pie', '-no-pie'):
        subprocess.run(['gcc-14', link, f'{seed}.s', '-o', 'probe'], check=True,
                       capture_output=True, timeout=30)
        result = subprocess.run(['./probe'], capture_output=True, timeout=5)
        assert result.returncode == expected, (seed, link, expected, result)
        count += 1
Path('probe').unlink()
assert count == 512, count
print('256 compiled; 512 executions agree')
"#,
        ])
        .output()
        .unwrap();
    println!("{}", String::from_utf8_lossy(&output.stdout));
    assert!(
        output.status.success(),
        "{output:?}; retained {}",
        directory.display()
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "256 compiled; 512 executions agree"
    );
    std::fs::remove_dir_all(directory).unwrap();
}
