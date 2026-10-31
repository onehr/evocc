/* Declarations of the functions of varargs_checks.inc under PREFIX. */
#define CAT2(a, b) a##b
#define CAT(a, b) CAT2(a, b)
#define NAME(x) CAT(PREFIX, x)

unsigned long NAME(longs)(int, ...);
unsigned long NAME(doubles)(int, ...);
unsigned long NAME(mixed)(const char *, ...);
unsigned long NAME(named1)(long, ...);
unsigned long NAME(named2)(long, long, ...);
unsigned long NAME(named3)(long, long, long, ...);
unsigned long NAME(named4)(long, long, long, long, ...);
unsigned long NAME(named5)(long, long, long, long, long, ...);
unsigned long NAME(named6)(long, long, long, long, long, long, ...);
unsigned long NAME(named7)(long, long, long, long, long, long, long, ...);
unsigned long NAME(named8)(long, long, long, long, long, long, long, long, ...);
unsigned long NAME(named9)(long, long, long, long, long, long, long, long, long, ...);
unsigned long NAME(sum_list)(int, va_list);
unsigned long NAME(forward)(int, ...);
unsigned long NAME(twice)(int, ...);
unsigned long NAME(aligned)(int, ...);
