/* Thread-local objects of the unit under test: one with an initial value,
 * one zero-filled, one static and one that the driver defines. Each thread
 * has its own copy of each. */
#ifndef TLS_H
#define TLS_H

/* Defined in tls_callee.c. */
int *tls_address(void);
int tls_bump(int by);
long tls_zero_step(void);
int tls_name(int index);
int tls_extern_step(void);

#endif
