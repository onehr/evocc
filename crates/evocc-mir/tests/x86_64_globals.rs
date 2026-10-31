use evocc_mir::Driver;
use std::fmt::Write as _;

#[test]
fn relative_label_initializers_keep_their_width_and_sign() {
    let mut source = String::from("global @labels origin=0 kind=file visibility=external size=16 align=8 bytes=00000000000000000000000000000000 initialized=1111111111111111 relocs=[(0, @f^b1, 0), (8, @f^b2, 0)]\n");
    let mut declarations = String::new();
    let mut checks = String::new();
    for (index, (bits, spelling)) in [(8, "char"), (16, "short"), (32, "int"), (64, "long")]
        .iter()
        .enumerate()
    {
        let bytes = bits / 8;
        writeln!(source, "global @delta{bits} origin={} kind=file visibility=external size={} align={bytes} bytes={} initialized={} relocs=[(0, @f^b2, 0, diff=@f^b1, bits={bits}), ({bytes}, @f^b1, 0, diff=@f^b2, bits={bits})]",
            index + 1, bytes * 2, "00".repeat(bytes * 2), "1".repeat(bytes * 2)).unwrap();
        writeln!(declarations, "extern signed {spelling} delta{bits}[2];").unwrap();
        writeln!(
            checks,
            "if (delta{bits}[0] != delta || delta{bits}[1] != -delta) return 1;"
        )
        .unwrap();
    }
    source.push_str("\nfunc @f() -> () cc = target_default\n    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }\n{\n^entry():\n    br ^b1()\n\n^b1():\n    br ^b2()\n\n^b2():\n    ret\n}\n");
    let module = evocc_evoir::parse_section9_module(source.as_bytes()).unwrap();
    let assembly =
        evocc_mir::compile_module_for(evocc_mir::Target::LinuxX86_64, &module, &|_| true).unwrap();
    for directive in [".byte", ".short", ".long", ".quad"] {
        assert!(
            assembly.contains(&format!("{directive} .Lf.2-.Lf.1")),
            "{assembly}"
        );
    }
    let directory = std::env::temp_dir().join(format!("evocc-x86-labels-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(directory.join("subject.s"), assembly).unwrap();
    std::fs::write(directory.join("driver.c"), format!("#include <stdint.h>\n{declarations}\nextern void *labels[2];\nint main(void) {{ intptr_t delta = (intptr_t)labels[1] - (intptr_t)labels[0]; if (delta <= 0 || delta > 127) return 2; {checks} return 0; }}\n")).unwrap();
    let llvm = Command::new("clang")
        .args(["-target", "x86_64-unknown-linux-gnu", "-c"])
        .arg(directory.join("subject.s"))
        .arg("-o")
        .arg(directory.join("llvm.o"))
        .output()
        .unwrap();
    assert!(
        llvm.status.success(),
        "{llvm:?}; retained {}",
        directory.display()
    );
    let output = Command::new("/usr/local/bin/container")
        .args(["run", "--rm", "--platform", "linux/amd64", "--network", "none", "--cpus", "2", "--memory", "2G", "-v"])
        .arg(format!("{}:/work", directory.display()))
        .args(["-w", "/work", "evo-nexlab-amd64:sealed", "sh", "-ec",
            "gcc-14 -c subject.s -o gnu.o; for object in gnu.o llvm.o; do gcc-14 driver.c $object -o probe; ./probe; done"])
        .output().unwrap();
    assert!(
        output.status.success(),
        "{output:?}; retained {}",
        directory.display()
    );
    std::fs::remove_dir_all(directory).unwrap();
}
use std::process::Command;

#[test]
fn data_addresses_relocations_and_interposition_survive_elf_links() {
    let directory = std::env::temp_dir().join(format!("evocc-x86-globals-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(
        directory.join("subject.c"),
        r#"
long exported = 17;
static long local = 23;
__attribute__((visibility("hidden"))) long hidden = 31;
long zero[4];
long *pointer = &exported;
long *local_pointer = &local;
const char text[] = "elf";
extern long external_value;
extern long reference(long);
long *object_address(void) { return &exported; }
long *hidden_address(void) { return &hidden; }
long exercise(void) {
    zero[3] = reference(external_value);
    return *pointer + *local_pointer + hidden + zero[3] + text[1];
}
int jump(int x) {
    static const void *labels[] = { &&first, &&second };
    goto *labels[x & 1];
first: return 11;
second: return 13;
}
"#,
    )
    .unwrap();
    let driver = Driver::locate().unwrap();
    let output = Command::new(driver.binary())
        .args(["--target=x86_64-unknown-linux-gnu", "--emit=asm"])
        .arg(directory.join("subject.c"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{output:?}; retained {}",
        directory.display()
    );
    let assembly = String::from_utf8(output.stdout).unwrap();
    assert!(assembly.contains("exported@GOTPCREL"));
    assert!(assembly.contains("external_value@GOTPCREL"));
    assert!(assembly.contains("reference@PLT"));
    assert!(assembly.contains("leaq hidden(%rip)"));
    assert!(assembly.contains(".hidden hidden"));
    assert!(assembly.contains(".quad exported"));
    assert!(assembly.contains(".quad .Ljump."));
    assert!(!assembly.contains(".xword"));
    std::fs::write(directory.join("subject.s"), assembly).unwrap();
    std::fs::write(
        directory.join("driver.c"),
        r#"
#include <stdio.h>
#include <stdlib.h>
extern long exported, zero[4];
extern long *object_address(void), *hidden_address(void), exercise(void);
extern int jump(int);
long external_value = 47;
long reference(long x) { return x + 7; }
#ifdef INTERPOSE
long exported = 41;
#endif
int main(void) {
    if (object_address() != &exported || *hidden_address() != 31 ||
        zero[0] || zero[1] || zero[2] || zero[3]) abort();
    if (exercise() != exported + 23 + 31 + 54 + 'l') abort();
    if (zero[3] != 54 || jump(0) != 11 || jump(1) != 13) abort();
    puts("globals agree");
    return 0;
}
"#,
    )
    .unwrap();
    let llvm = Command::new("clang")
        .args(["-target", "x86_64-unknown-linux-gnu", "-c"])
        .arg(directory.join("subject.s"))
        .arg("-o")
        .arg(directory.join("llvm.o"))
        .output()
        .unwrap();
    assert!(
        llvm.status.success(),
        "{llvm:?}; retained {}",
        directory.display()
    );
    let output = Command::new("/usr/local/bin/container")
        .args(["run", "--rm", "--platform", "linux/amd64", "--network", "none", "--cpus", "2", "--memory", "2G", "-v"])
        .arg(format!("{}:/work", directory.display()))
        .args(["-w", "/work", "evo-nexlab-amd64:sealed", "sh", "-ec",
            "gcc-14 -c subject.s -o gnu.o; for object in gnu.o llvm.o; do for model in -pie -no-pie; do gcc-14 $model driver.c $object -o probe; ./probe; done; gcc-14 -shared $object -o libsubject.so; gcc-14 -DINTERPOSE driver.c -L. -lsubject -Wl,-rpath,/work -o probe; ./probe; done"])
        .output().unwrap();
    assert!(
        output.status.success(),
        "{output:?}; retained {}",
        directory.display()
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout)
            .matches("globals agree")
            .count(),
        6
    );
    println!("GNU and LLVM: PIE, non-PIE and shared interposition agree");
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn the_module_emitter_that_takes_a_target_serves_x86_64() {
    let global = evocc_evoir::parse_global_text(
        "global @value origin=0 kind=file visibility=external size=8 align=8 bytes=0700000000000000 initialized=11111111",
    )
    .unwrap();
    let text = evocc_mir::emit_module_for(evocc_mir::Target::LinuxX86_64, &[], &[global]);
    assert!(text.contains("value:"), "{text}");
    assert!(text.contains(".section .note.GNU-stack"), "{text}");
}
