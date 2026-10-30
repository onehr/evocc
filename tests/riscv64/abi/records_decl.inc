/* Declarations of the functions of records_checks.inc under PREFIX. */
#define CAT2(a, b) a##b
#define CAT(a, b) CAT2(a, b)
#define NAME(x) CAT(PREFIX, x)

unsigned long NAME(small)(R1 a, R3 b, R12 c, R16 d);
unsigned long NAME(aligned)(R16A a, R16B b);
unsigned long NAME(odd_aligned)(long x, R16A a);
unsigned long NAME(big)(R24 a, R17 b, long tail);
unsigned long NAME(split7)(long r0, long r1, long r2, long r3, long r4, long r5, long r6, R16 s, long after);
unsigned long NAME(split7_aligned)(long r0, long r1, long r2, long r3, long r4, long r5, long r6, R16A s, long after);
unsigned long NAME(stack8)(long r0, long r1, long r2, long r3, long r4, long r5, long r6, long r7, R16 s, long after);
unsigned long NAME(stack8_aligned)(long r0, long r1, long r2, long r3, long r4, long r5, long r6, long r7, long x, R16A s, long after);
unsigned long NAME(stack_big)(long r0, long r1, long r2, long r3, long r4, long r5, long r6, long r7, R24 a, long after);
unsigned long NAME(mixed)(R1 a, RPAD b, RMIX c, RPK d, RNEST e, RPTR f, RBITS g);
unsigned long NAME(mutate)(R24 a, R16 b);
R1 NAME(ret1)(long x);
R3 NAME(ret3)(long x);
R12 NAME(ret12)(long x);
R16 NAME(ret16)(long x);
R16A NAME(ret16a)(long x);
R16B NAME(ret16b)(long x);
RPAD NAME(retpad)(long x);
RPK NAME(retpk)(long x);
R24 NAME(ret24)(long x);
R17 NAME(ret17)(long x);
R24 NAME(ret24_stack)(long r0, long r1, long r2, long r3, long r4, long r5, long r6, long r7, long x);
R16 NAME(echo16)(R16 s);
R24 NAME(echo24)(R24 s);
R16A NAME(echo_pair)(long skip, R16A s, long tail);
