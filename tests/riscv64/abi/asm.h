/* Inline assembly with operands: general registers read and written, an
 * immediate, a read-write register, a tied input, an early-clobber output,
 * a memory operand and the memory and cc clobbers. The driver checks what the
 * instructions compute. */
#ifndef ASM_H
#define ASM_H

/* Defined in asm_callee.c. */
long as_add(long, long);
long as_increment(long);
long as_immediate(long);
long as_tied(long);
long as_early(long, long);
long as_pair(long, long, long *);
void as_store(long *, long);
long as_load(long *);
long as_fence_order(long *, long);
int as_narrow(int, int);

#endif
