/* The unit under test for inline assembly. EvoCC compiles it. It includes no
 * system header. */
#include "asm.h"

long as_add(long a, long b)
{
    long r;
    __asm__("add %0, %1, %2" : "=r"(r) : "r"(a), "r"(b));
    return r;
}

long as_increment(long a)
{
    __asm__ volatile("addi %0, %0, 1" : "+r"(a));
    return a;
}

long as_immediate(long a)
{
    long r;
    __asm__("addi %0, %1, %2" : "=r"(r) : "r"(a), "i"(100));
    return r;
}

long as_tied(long a)
{
    long r;
    __asm__("slli %0, %0, 3" : "=r"(r) : "0"(a));
    return r;
}

/* The output is written before the inputs are read, so it must not share a
 * register with either of them. */
long as_early(long a, long b)
{
    long r;
    __asm__("mv %0, %1\n\tadd %0, %0, %2" : "=&r"(r) : "r"(a), "r"(b));
    return r;
}

/* Two outputs, named, and an input that the template reads twice. */
long as_pair(long a, long b, long *second)
{
    long low, high;
    __asm__("add %[low], %[x], %[y]\n\tsub %[high], %[x], %[y]"
            : [low] "=&r"(low), [high] "=&r"(high)
            : [x] "r"(a), [y] "r"(b));
    *second = high;
    return low;
}

void as_store(long *p, long v)
{
    __asm__ volatile("sd %1, %0" : "=m"(*p) : "r"(v));
}

long as_load(long *p)
{
    long r;
    __asm__ volatile("ld %0, %1" : "=r"(r) : "m"(*p));
    return r;
}

/* A fence with the memory clobber orders the two stores and the load. */
long as_fence_order(long *p, long v)
{
    *p = v;
    __asm__ volatile("fence rw, rw" ::: "memory");
    return *p + 1;
}

/* A 32-bit operand and a percent sign. */
int as_narrow(int a, int b)
{
    int r;
    __asm__("addw %0, %1, %2 # 100%%" : "=r"(r) : "r"(a), "r"(b));
    return r;
}
