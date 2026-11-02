//! The C programs of the thread-local storage lanes of x86-64 Linux and
//! aarch64 Darwin, so that both compilers of one target build the same text.

/// The unit under test. It defines thread objects, uses one that the driver
/// defines and hands out addresses.
pub const UNIT: &str = r#"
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
pub const DRIVER: &str = r#"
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

/// A program that opens the shared object named by its first argument.
pub const LOADER: &str = r#"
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
