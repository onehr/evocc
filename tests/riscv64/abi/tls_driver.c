/* The caller for thread-local storage. GCC compiles it. The main thread and a
 * second thread both call the unit under test, and each must see its own
 * copy of every object. */
#include <pthread.h>
#include <stdio.h>

#include "tls.h"

_Thread_local int driver_value = 100;

static int failed;

static void report(const char *name, int ok)
{
    printf("tls.%s %s\n", name, ok ? "ok" : "FAIL");
    if (!ok) {
        failed = 1;
    }
}

static int *main_address;

static void *other_thread(void *unused)
{
    (void)unused;
    report("thread-address", tls_address() != main_address);
    report("thread-initial", tls_bump(1) == 8 && tls_zero_step() == 0 && tls_name(2) == 3);
    report("thread-extern", tls_extern_step() == 101);
    return 0;
}

int main(void)
{
    main_address = tls_address();
    report("address", tls_address() == main_address);
    report("initial", tls_bump(0) == 7 && tls_zero_step() == 0 && tls_name(1) == 2);
    report("extern", tls_extern_step() == 101 && driver_value == 101);
    tls_bump(5);
    tls_zero_step();
    pthread_t thread;
    pthread_create(&thread, 0, other_thread, 0);
    pthread_join(thread, 0);
    report("main-intact", tls_bump(0) == 12 && tls_zero_step() == 2 && driver_value == 101);
    return failed;
}
