//! Thread-local storage on aarch64-apple-darwin (M5b). EvoCC writes the
//! thread variables as Apple clang does: a descriptor of three words in
//! `__thread_vars`, the initial value in `__thread_data` or `__thread_bss`, and
//! an access that loads the descriptor through `@TLVPPAGE` and calls its
//! thunk. The tests build with EvoCC, link and run with the tools of the host,
//! and compare with Apple clang.
#![cfg(target_os = "macos")]

mod tls_programs;

use std::path::PathBuf;
use std::process::{Command, Output};
use tls_programs::{DRIVER, LOADER, UNIT};

const DARWIN: &str = "--target=aarch64-apple-darwin";

/// A fresh directory, kept when a test fails.
struct Work(PathBuf);

impl Work {
    fn new(label: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("evocc-darwin-tls-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn run(&self, program: &str, args: &[&str]) -> Output {
        Command::new(program)
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }

    /// Run a command that must succeed and return what it printed.
    fn ok(&self, program: &str, args: &[&str]) -> String {
        let output = self.run(program, args);
        assert!(
            output.status.success(),
            "{program} {args:?}\n{}\n{}\nretained {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
            self.0.display()
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn evocc(&self, args: &[&str]) -> String {
        self.ok(env!("CARGO_BIN_EXE_evocc"), args)
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

/// A variant is a unit and a driver: Apple clang builds both, or EvoCC builds
/// the unit at -O0 or at -O2, or EvoCC builds the driver.
const VARIANTS: [(&str, &str, &str); 4] = [
    ("clang", "unit.clang.o", "driver.clang.o"),
    ("unit0", "unit.evocc0.o", "driver.clang.o"),
    ("unit2", "unit.evocc2.o", "driver.clang.o"),
    ("driver", "unit.clang.o", "driver.evocc.o"),
];

#[test]
fn thread_variables_run_as_apple_clang_runs_them_in_an_executable_and_a_dynamic_library() {
    let work = Work::new("run");
    for (name, text) in [("unit.c", UNIT), ("driver.c", DRIVER), ("loader.c", LOADER)] {
        std::fs::write(work.0.join(name), text).unwrap();
    }
    work.ok("clang", &["-O0", "-c", "unit.c", "-o", "unit.clang.o"]);
    work.ok("clang", &["-O0", "-c", "driver.c", "-o", "driver.clang.o"]);
    for level in ["-O0", "-O2"] {
        let object = format!("unit.evocc{}", &level[2..]);
        work.evocc(&[DARWIN, "-S", level, "unit.c", "-o", &format!("{object}.s")]);
        work.ok(
            "clang",
            &["-c", &format!("{object}.s"), "-o", &format!("{object}.o")],
        );
    }
    work.evocc(&[DARWIN, "-S", "driver.c", "-o", "driver.evocc.s"]);
    work.ok("clang", &["-c", "driver.evocc.s", "-o", "driver.evocc.o"]);
    work.ok("clang", &["-O0", "loader.c", "-o", "loader"]);
    let mut outputs = Vec::new();
    for (variant, unit, driver) in VARIANTS {
        // An executable: the unit and the driver are linked together.
        work.ok("clang", &[unit, driver, "-o", &format!("exe.{variant}")]);
        let executable = work.ok(&format!("./exe.{variant}"), &[]);
        // A dynamic library: the unit is a dylib that the driver links and
        // that a program opens with dlopen. The dylib leaves `t_ext` to the
        // executable that defines it.
        let library = format!("libtlsunit_{variant}.dylib");
        work.ok(
            "clang",
            &[
                "-dynamiclib",
                unit,
                "-o",
                &library,
                "-Wl,-undefined,dynamic_lookup",
                &format!("-Wl,-install_name,@rpath/{library}"),
            ],
        );
        work.ok(
            "clang",
            &[
                driver,
                "-o",
                &format!("dyn.{variant}"),
                "-L.",
                &format!("-ltlsunit_{variant}"),
                "-Wl,-rpath,@executable_path",
            ],
        );
        let dynamic = work.ok(&format!("./dyn.{variant}"), &[]);
        let loaded = work.ok("./loader", &[&format!("./{library}")]);
        outputs.push((variant, executable, dynamic, loaded));
    }
    let (_, executable, dynamic, loaded) = &outputs[0];
    assert!(executable.contains("addresses 1 1 1"), "{executable}");
    assert_eq!(executable, dynamic);
    assert!(loaded.contains("loader threads"), "{loaded}");
    for (variant, other_executable, other_dynamic, other_loaded) in &outputs[1..] {
        assert_eq!(other_executable, executable, "{variant} executable");
        assert_eq!(other_dynamic, dynamic, "{variant} dynamic library");
        if *variant != "driver" {
            assert_eq!(other_loaded, loaded, "{variant} dlopen");
        }
    }
}

/// The unit for the text checks: an initialized, a zero, a static and an
/// external thread variable.
const FORMS: &str = r#"
__thread int t_init = 5;
__thread int t_zero;
extern __thread int t_ext;
static __thread int t_static = 3;
int *a_init(void) { return &t_init; }
int *a_ext(void) { return &t_ext; }
int get_zero(void) { return t_zero + t_static; }
"#;

#[test]
fn the_descriptors_the_sections_and_the_access_are_those_of_apple_clang() {
    let work = Work::new("forms");
    std::fs::write(work.0.join("forms.c"), FORMS).unwrap();
    work.evocc(&[DARWIN, "-S", "forms.c", "-o", "evocc.s"]);
    work.ok("clang", &["-S", "forms.c", "-o", "clang.s"]);
    let assembly = std::fs::read_to_string(work.0.join("evocc.s")).unwrap();
    for wanted in [
        // The access of every form, a definition, a static and an external.
        "adrp x0, _t_init@TLVPPAGE\n    ldr x0, [x0, _t_init@TLVPPAGEOFF]\n    ldr x1, [x0]\n    blr x1",
        "adrp x0, _t_ext@TLVPPAGE\n    ldr x0, [x0, _t_ext@TLVPPAGEOFF]\n    ldr x1, [x0]\n    blr x1",
        "adrp x0, _t_zero@TLVPPAGE",
        // The initial values and the descriptors.
        ".section __DATA,__thread_data,thread_local_regular",
        "_t_init$tlv$init:\n    .long 5",
        ".tbss _t_zero$tlv$init, 4, 2",
        ".section __DATA,__thread_vars,thread_local_variables",
        "_t_init:\n    .quad __tlv_bootstrap\n    .quad 0\n    .quad _t_init$tlv$init",
        "_t_zero:\n    .quad __tlv_bootstrap\n    .quad 0\n    .quad _t_zero$tlv$init",
    ] {
        assert!(assembly.contains(wanted), "no {wanted:?} in\n{assembly}");
    }
    assert!(assembly.contains(".globl _t_init"));
    assert!(!assembly.contains(".globl _t_static"));
    // The objects hold the same sections and the same number of descriptors.
    work.ok("clang", &["-c", "evocc.s", "-o", "evocc.o"]);
    work.ok("clang", &["-c", "clang.s", "-o", "clang.o"]);
    let sizes = |object: &str| {
        work.ok("size", &["-m", object])
            .lines()
            .filter(|line| line.trim_start().starts_with("Section __thread"))
            .map(|line| line.trim().to_owned())
            .collect::<Vec<_>>()
    };
    let (ours, theirs) = (sizes("evocc.o"), sizes("clang.o"));
    assert_eq!(ours.len(), 3, "{ours:?}");
    assert_eq!(ours, theirs);
    let symbols = |object: &str| {
        let mut names = work
            .ok("nm", &["-m", object])
            .lines()
            .filter(|line| line.contains("__thread_vars"))
            .map(|line| line.split_whitespace().last().unwrap().to_owned())
            .collect::<Vec<_>>();
        names.sort();
        names
    };
    assert_eq!(symbols("evocc.o"), symbols("clang.o"));
}
