//! Thread-local storage on x86-64 (M5b, design Section 3.8). EvoCC follows
//! GCC 14: local-exec or initial-exec in an executable, general-dynamic or
//! local-dynamic under `-fPIC`, with the padded general-dynamic sequence that
//! the linker relaxes. A unit built by EvoCC and a driver built by GCC share
//! objects in both directions, in a static executable, in a PIE and in a
//! shared object, under Rosetta and under `qemu-x86_64 -cpu qemu64`.

mod x86_64_lane;
use x86_64_lane::{amd64, compile, directory, expect_success, printed, qemu};

/// The unit under test. It defines thread objects, uses one that the driver
/// defines and hands out addresses.
const UNIT: &str = r#"
__thread int t_init = 5;
__thread int t_zero;
_Thread_local long t_long = 7;
static __thread int t_static = 3;
static __thread char t_bytes[3] = {1, 2, 3};
extern __thread int t_ext;
int *addr_init(void) { return &t_init; }
int *addr_zero(void) { return &t_zero; }
int *addr_static(void) { return &t_static; }
int *addr_ext(void) { return &t_ext; }
int get_init(void) { return t_init; }
void set_init(int v) { t_init = v; }
int get_zero(void) { return t_zero; }
long get_long(void) { return t_long; }
int get_static(void) { return t_static + t_bytes[2]; }
void set_static(int v) { t_static = v; t_bytes[2] = (char)v; }
int get_ext(void) { return t_ext; }
void set_ext(int v) { t_ext = v; }
int counter(void) { static __thread int c = 11; return ++c; }
static void bump(int *p) { *p += 1; }
int through_pointer(void) { bump(&t_init); bump(&t_zero); bump(&t_ext); return t_init * 10000 + t_zero * 100 + t_ext; }
"#;

/// The driver uses the objects of the unit directly, defines `t_ext` and
/// starts two threads that each change their own copy.
const DRIVER: &str = r#"
#include <pthread.h>
#include <stdio.h>
extern __thread int t_init;
extern __thread int t_zero;
extern __thread long t_long;
__thread int t_ext = 42;
int *addr_init(void); int *addr_zero(void); int *addr_static(void); int *addr_ext(void);
int get_init(void); void set_init(int); int get_zero(void); long get_long(void);
int get_static(void); void set_static(int); int get_ext(void); void set_ext(int);
int counter(void); int through_pointer(void);
struct report { int before, init, zero, direct, stat, ext, first, second, through; long big; };
static struct report reports[2];
static void *worker(void *argument)
{
    int id = (int)(long)argument;
    struct report *r = &reports[id - 1];
    r->before = get_init() * 1000 + get_zero() + get_ext() * 100000;
    set_init(100 + id);
    set_static(10 + id);
    set_ext(200 + id);
    t_zero = 300 + id;
    t_long = 400 + id;
    *addr_init() += 1;
    r->init = get_init();
    r->zero = get_zero();
    r->direct = t_init * 1000 + t_zero;
    r->stat = get_static();
    r->ext = get_ext();
    r->first = counter();
    r->second = counter();
    r->through = through_pointer();
    r->big = get_long();
    return 0;
}
int main(void)
{
    pthread_t threads[2];
    printf("main start %d %d %ld %d %d\n", get_init(), get_zero(), get_long(), get_static(), get_ext());
    set_init(7);
    set_static(8);
    int first = counter();
    int second = counter();
    printf("main counter %d %d\n", first, second);
    for (long i = 1; i <= 2; ++i)
        pthread_create(&threads[i - 1], 0, worker, (void *)i);
    for (int i = 0; i < 2; ++i)
        pthread_join(threads[i], 0);
    for (int i = 0; i < 2; ++i)
        printf("thread %d: before %d init %d zero %d direct %d static %d ext %d counter %d %d through %d long %ld\n", i + 1,
               reports[i].before, reports[i].init, reports[i].zero, reports[i].direct, reports[i].stat, reports[i].ext,
               reports[i].first, reports[i].second, reports[i].through, reports[i].big);
    printf("main after %d %d %ld %d %d\n", get_init(), get_zero(), get_long(), get_static(), get_ext());
    printf("addresses %d %d %d\n", addr_init() == &t_init, addr_zero() == &t_zero, addr_ext() == &t_ext);
    return 0;
}
"#;

/// A GCC program that loads the shared object with `dlopen`.
const LOADER: &str = r#"
#include <dlfcn.h>
#include <pthread.h>
#include <stdio.h>
__thread int t_ext = 42;
static int (*get_init)(void);
static void (*set_init)(int);
static int (*get_ext)(void);
static void (*set_ext)(int);
static int (*counter)(void);
static void *worker(void *argument)
{
    set_init(50 + (int)(long)argument);
    set_ext(60 + (int)(long)argument);
    return (void *)(long)(get_init() * 1000 + get_ext() + counter());
}
int main(int argc, char **argv)
{
    void *library = argc > 1 ? dlopen(argv[1], RTLD_NOW) : 0;
    if (!library) { puts(dlerror()); return 1; }
    get_init = (int (*)(void))dlsym(library, "get_init");
    set_init = (void (*)(int))dlsym(library, "set_init");
    get_ext = (int (*)(void))dlsym(library, "get_ext");
    set_ext = (void (*)(int))dlsym(library, "set_ext");
    counter = (int (*)(void))dlsym(library, "counter");
    pthread_t threads[2];
    void *results[2];
    printf("loader main %d %d\n", get_init(), get_ext());
    for (long i = 1; i <= 2; ++i) {
        pthread_create(&threads[i - 1], 0, worker, (void *)i);
        pthread_join(threads[i - 1], &results[i - 1]);
    }
    printf("loader threads %ld %ld main %d %d\n", (long)results[0], (long)results[1], get_init(), get_ext());
    return 0;
}
"#;

/// The mode of a link: how the units are compiled and linked.
struct Mode {
    name: &'static str,
    /// The option of both compilers.
    compile: &'static str,
    /// The link of an executable.
    link: &'static str,
}

const MODES: [Mode; 3] = [
    Mode {
        name: "static",
        compile: "-fno-pic",
        link: "-static",
    },
    Mode {
        name: "pie",
        compile: "-fPIE",
        link: "-pie",
    },
    // The unit is a shared object that the executable links and a GCC loader
    // opens.
    Mode {
        name: "shared",
        compile: "-fPIC",
        link: "-pie",
    },
];

/// A variant is a unit and a driver: GCC builds both, or EvoCC builds the unit
/// at -O0 or at -O2, or EvoCC builds the driver.
const VARIANTS: [(&str, &str, &str); 4] = [
    ("gcc", "unit.gcc.o", "driver.gcc.o"),
    ("unit0", "unit.evocc0.o", "driver.gcc.o"),
    ("unit2", "unit.evocc2.o", "driver.gcc.o"),
    ("driver", "unit.gcc.o", "driver.evocc.o"),
];

#[test]
fn thread_objects_run_as_gcc_14_runs_them_in_a_static_executable_a_pie_and_a_shared_object() {
    let directory = directory("tls");
    std::fs::write(directory.join("unit.c"), UNIT).unwrap();
    std::fs::write(directory.join("driver.c"), DRIVER).unwrap();
    std::fs::write(directory.join("loader.c"), LOADER).unwrap();
    let mut script = String::from(
        "set +e\nfail=0\n\
         mkdir -p root/lib64 root/lib/x86_64-linux-gnu\n\
         cp -L /lib64/ld-linux-x86-64.so.2 root/lib64/\n\
         for l in libc.so.6 libm.so.6 libpthread.so.0 libdl.so.2 libgcc_s.so.1; do cp -L /lib/x86_64-linux-gnu/$l root/lib/x86_64-linux-gnu/ 2>/dev/null; done\n",
    );
    let mut run = String::new();
    let mut qemu_script = String::new();
    for mode in &MODES {
        let (m, c, l) = (mode.name, mode.compile, mode.link);
        for level in ["-O0", "-O2"] {
            compile(&directory, &format!("unit-{m}{level}"), &[c, level], UNIT);
        }
        compile(&directory, &format!("driver-{m}"), &[c, "-O0"], DRIVER);
        script.push_str(&format!(
            "mkdir -p {m}\n\
             gcc-14 -O0 {c} -c unit.c -o {m}/unit.gcc.o || fail=1\n\
             gcc-14 -O0 {c} -c driver.c -o {m}/driver.gcc.o || fail=1\n\
             gcc-14 -c unit-{m}-O0.s -o {m}/unit.evocc0.o || fail=1\n\
             gcc-14 -c unit-{m}-O2.s -o {m}/unit.evocc2.o || fail=1\n\
             gcc-14 -c driver-{m}.s -o {m}/driver.evocc.o || fail=1\n"
        ));
        for (variant, unit, driver) in VARIANTS {
            let (to_run, to_qemu) = if m == "shared" {
                script.push_str(&format!(
                    "(cd {m} && gcc-14 -shared {unit} -o libtlsunit_{variant}.so && \
                     gcc-14 {driver} {l} -L. -ltlsunit_{variant} -Wl,-rpath,'$ORIGIN' -pthread -o prog.{variant} && \
                     gcc-14 -O0 -rdynamic ../loader.c -o loader.{variant} -ldl -pthread) || fail=1\n"
                ));
                (
                    format!("(cd {m} && ./prog.{variant} > ../{m}.{variant}.rosetta 2>&1; ./loader.{variant} ./libtlsunit_{variant}.so > ../{m}.{variant}.loader.rosetta 2>&1)\n"),
                    format!("(cd {m} && qemu-x86_64 -cpu qemu64 -E LD_LIBRARY_PATH=. -L ../root ./prog.{variant} > ../{m}.{variant}.qemu 2>&1; qemu-x86_64 -cpu qemu64 -E LD_LIBRARY_PATH=. -L ../root ./loader.{variant} ./libtlsunit_{variant}.so > ../{m}.{variant}.loader.qemu 2>&1)\n"),
                )
            } else {
                script.push_str(&format!(
                    "(cd {m} && gcc-14 {unit} {driver} {l} -pthread -o prog.{variant}) || fail=1\n"
                ));
                (
                    format!("(cd {m} && ./prog.{variant} > ../{m}.{variant}.rosetta 2>&1)\n"),
                    format!("(cd {m} && qemu-x86_64 -cpu qemu64 -L ../root ./prog.{variant} > ../{m}.{variant}.qemu 2>&1)\n"),
                )
            };
            run.push_str(&to_run);
            qemu_script.push_str(&to_qemu);
        }
    }
    script.push_str("true\n");
    script.push_str(&run);
    script.push_str("exit $fail\n");
    expect_success("build and Rosetta", &amd64(&directory, &script), &directory);
    qemu_script.push_str("true\n");
    expect_success("QEMU", &qemu(&directory, &qemu_script), &directory);
    for mode in &MODES {
        for runtime in ["rosetta", "qemu"] {
            let oracle = printed(&directory, &format!("{}.gcc.{runtime}", mode.name));
            assert!(
                oracle.contains("addresses 1 1 1"),
                "{} {runtime}: GCC printed {oracle:?}",
                mode.name
            );
            for variant in ["unit0", "unit2", "driver"] {
                assert_eq!(
                    printed(&directory, &format!("{}.{variant}.{runtime}", mode.name)),
                    oracle,
                    "{} {variant} {runtime}; retained {}",
                    mode.name,
                    directory.display()
                );
            }
        }
    }
    for runtime in ["rosetta", "qemu"] {
        let oracle = printed(&directory, &format!("shared.gcc.loader.{runtime}"));
        assert!(oracle.contains("loader threads"), "{runtime}: {oracle:?}");
        for variant in ["unit0", "unit2"] {
            assert_eq!(
                printed(&directory, &format!("shared.{variant}.loader.{runtime}")),
                oracle,
                "loader {variant} {runtime}; retained {}",
                directory.display()
            );
        }
    }
    std::fs::remove_dir_all(directory).unwrap();
}

/// The unit for the model checks. Its functions take the address of each kind
/// of object.
const MODELS: &str = r#"
__thread int t_init = 5;
__thread int t_zero;
extern __thread int t_ext;
static __thread int t_static = 3;
__attribute__((visibility("hidden"))) __thread int t_hidden = 4;
__attribute__((tls_model("local-exec"))) __thread int t_exact;
int *a_init(void) { return &t_init; }
int *a_zero(void) { return &t_zero; }
int *a_ext(void) { return &t_ext; }
int *a_static(void) { return &t_static; }
int *a_hidden(void) { return &t_hidden; }
int *a_exact(void) { return &t_exact; }
int sum(void) { return t_init + t_zero + t_ext + t_static + t_hidden + t_exact; }
"#;

/// The text of one function of an assembly file.
fn function<'a>(assembly: &'a str, name: &str) -> &'a str {
    let start = assembly
        .find(&format!("\n{name}:\n"))
        .unwrap_or_else(|| panic!("no function {name}"));
    let end = assembly[start..]
        .find(&format!(".size {name},"))
        .unwrap_or_else(|| panic!("no end of {name}"));
    &assembly[start..start + end]
}

#[test]
fn the_model_of_each_thread_object_follows_gcc_14() {
    let directory = directory("tls-model");
    // (options, function, what the function must hold, what it must not hold)
    #[allow(clippy::type_complexity)]
    let rows: &[(&[&str], &str, &[&str], &[&str])] = &[
        (
            &["-fno-pic"],
            "a_init",
            &["movq %fs:0, ", "$t_init@tpoff"],
            &["__tls_get_addr"],
        ),
        (
            &["-fno-pic"],
            "a_zero",
            &["$t_zero@tpoff"],
            &["__tls_get_addr"],
        ),
        (
            &["-fno-pic"],
            "a_static",
            &["$t_static@tpoff"],
            &["__tls_get_addr"],
        ),
        (
            &["-fno-pic"],
            "a_ext",
            &["t_ext@gottpoff(%rip)", "%fs:0"],
            &["__tls_get_addr"],
        ),
        (
            &["-fPIE"],
            "a_init",
            &["$t_init@tpoff"],
            &["__tls_get_addr"],
        ),
        (
            &["-fPIE"],
            "a_ext",
            &["t_ext@gottpoff(%rip)"],
            &["__tls_get_addr"],
        ),
        (
            &["-fPIE", "-O2"],
            "a_hidden",
            &["$t_hidden@tpoff"],
            &["__tls_get_addr"],
        ),
        (
            &["-fPIC"],
            "a_init",
            &[
                "data16 leaq t_init@tlsgd(%rip), %rdi",
                ".value 0x6666",
                "rex64",
                "call __tls_get_addr@PLT",
            ],
            &["tlsld", "tpoff"],
        ),
        (
            &["-fPIC"],
            "a_ext",
            &["t_ext@tlsgd(%rip), %rdi", "call __tls_get_addr@PLT"],
            &["tlsld"],
        ),
        (
            &["-fPIC"],
            "a_static",
            &["t_static@tlsgd(%rip), %rdi"],
            &["tlsld"],
        ),
        (
            &["-fPIC", "-O2"],
            "a_static",
            &[
                "leaq t_static@tlsld(%rip), %rdi",
                "call __tls_get_addr@PLT",
                "$t_static@dtpoff",
            ],
            &["tlsgd", "rex64"],
        ),
        (
            &["-fPIC", "-O2"],
            "a_hidden",
            &["t_hidden@tlsld(%rip), %rdi", "$t_hidden@dtpoff"],
            &["tlsgd"],
        ),
        (
            &["-fPIC", "-O2"],
            "a_init",
            &["t_init@tlsgd(%rip), %rdi"],
            &["tlsld"],
        ),
        (
            &["-fPIC", "-O2"],
            "a_ext",
            &["t_ext@tlsgd(%rip), %rdi"],
            &["tlsld"],
        ),
        (
            &["-fPIC", "-ftls-model=initial-exec"],
            "a_init",
            &["t_init@gottpoff(%rip)"],
            &["__tls_get_addr"],
        ),
        (
            &["-fPIC"],
            "a_exact",
            &["$t_exact@tpoff"],
            &["__tls_get_addr"],
        ),
    ];
    for (index, (options, name, wanted, unwanted)) in rows.iter().enumerate() {
        let label = format!("model{index}");
        compile(&directory, &label, options, MODELS);
        let assembly = std::fs::read_to_string(directory.join(format!("{label}.s"))).unwrap();
        let body = function(&assembly, name);
        for text in *wanted {
            assert!(
                body.contains(text),
                "{options:?} {name}: no {text:?} in{body}"
            );
        }
        for text in *unwanted {
            assert!(
                !body.contains(text),
                "{options:?} {name}: {text:?} in{body}"
            );
        }
        // The data side: the sections and the symbol type of GCC.
        assert!(
            assembly.contains(".section .tdata,\"awT\",%progbits"),
            "{label}"
        );
        assert!(
            assembly.contains(".section .tbss,\"awT\",%nobits"),
            "{label}"
        );
        assert!(assembly.contains(".type t_init, %tls_object"), "{label}");
    }
    std::fs::remove_dir_all(directory).unwrap();
}

/// A general-dynamic access is 16 bytes in the bytes of GCC, and the linker
/// rewrites it to local-exec in an executable; local-dynamic becomes a read of
/// the thread pointer. The relocations are those of GCC.
#[test]
fn the_linker_relaxes_the_padded_sequences_of_evocc() {
    let directory = directory("tls-relax");
    compile(&directory, "gd", &["-fPIC"], MODELS);
    compile(&directory, "ld", &["-fPIC", "-O2"], MODELS);
    std::fs::write(
        directory.join("main.c"),
        "int *a_init(void); int *a_static(void); __thread int t_ext = 1;\n\
         int main(void) { return (*a_init() == 5 && *a_static() == 3) ? 0 : 1; }\n",
    )
    .unwrap();
    let script = "set -e\n\
        gcc-14 -c gd.s -o gd.o; gcc-14 -c ld.s -o ld.o\n\
        objdump -dr gd.o > gd.dump\n\
        objdump -dr ld.o > ld.dump\n\
        gcc-14 -c main.c -o main.o\n\
        gcc-14 -static main.o gd.o -o gd.exe; gcc-14 -static main.o ld.o -o ld.exe\n\
        objdump -d gd.exe > gd.exe.dump; objdump -d ld.exe > ld.exe.dump\n\
        ./gd.exe; echo gd=$?; ./ld.exe; echo ld=$?\n";
    let output = amd64(&directory, script);
    expect_success("link", &output, &directory);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("gd=0") && text.contains("ld=0"), "{text}");
    let object = printed(&directory, "gd.dump");
    let access = object
        .split("<a_init>:")
        .nth(1)
        .and_then(|rest| rest.split("ret").next())
        .unwrap();
    assert!(
        access.contains("66 48 8d 3d") || access.contains("data16 lea"),
        "{access}"
    );
    assert!(
        access.contains("R_X86_64_TLSGD") && access.contains("R_X86_64_PLT32"),
        "{access}"
    );
    let relaxed = printed(&directory, "gd.exe.dump");
    let body = relaxed
        .split("<a_init>:")
        .nth(1)
        .and_then(|rest| rest.split("ret").next())
        .unwrap();
    assert!(
        body.contains("%fs:0x0,%rax") && !body.contains("__tls_get_addr"),
        "{body}"
    );
    let relaxed = printed(&directory, "ld.exe.dump");
    let body = relaxed
        .split("<a_static>:")
        .nth(1)
        .and_then(|rest| rest.split("ret").next())
        .unwrap();
    assert!(
        body.contains("%fs:0x0,%rax") && !body.contains("__tls_get_addr"),
        "{body}"
    );
    std::fs::remove_dir_all(directory).unwrap();
}
