/* Variadic callees and callers (docs/design/riscv64-linux.md, Section 3.3): an
 * anonymous argument follows the integer convention, a double travels in an
 * integer register, an __int128 starts at an even register, a record of two
 * words is split like a named one, and a larger record goes by reference.
 * The save area lies directly below the incoming stack arguments, so one
 * pointer walks registers and stack. Both units include this header and the
 * .inc files. A check returns a mask: bit n is set when the value that bit n
 * names differs from the one the caller passed. */
#ifndef VARARGS_H
#define VARARGS_H

#define va_list __builtin_va_list
#define va_start(ap, last) __builtin_va_start(ap, last)
#define va_arg(ap, type) __builtin_va_arg(ap, type)
#define va_end(ap) __builtin_va_end(ap)
#define va_copy(to, from) __builtin_va_copy(to, from)

#define DIFF(value, expected, bit) ((unsigned long)((value) != (expected)) << (bit))

typedef struct { long a, b; } V16;
typedef struct { long a, b, c; } V24;
typedef struct { int i; short s; char c; } V8;

#define L(n) ((long)(1000 + 7 * (n)))
#define D(n) (1.5 + 0.25 * (n))
#define WIDE_HIGH 0x0123456789abcdefUL
#define WIDE_LOW 0xfedcba9876543210UL
#define WIDE(n) ((((__int128)WIDE_HIGH) << 64 | WIDE_LOW) + (n))

#endif
