/* Each atomic operation at each order, on words, double words, bytes,
 * halfwords and a pointer, and the barriers. */
int g32; long g64; unsigned char g8; unsigned short g16; int *gp;
int main(void) {
    int r = 0;
    __atomic_store_n(&g32, 5, __ATOMIC_SEQ_CST);
    r += __atomic_load_n(&g32, __ATOMIC_ACQUIRE);
    r += __atomic_fetch_add(&g32, 3, __ATOMIC_RELAXED);
    r += __atomic_fetch_sub(&g32, 2, __ATOMIC_SEQ_CST);
    r += __atomic_fetch_and(&g32, 4, __ATOMIC_ACQ_REL);
    r += __atomic_fetch_or(&g32, 1, __ATOMIC_RELEASE);
    r += __atomic_fetch_xor(&g32, 7, __ATOMIC_ACQUIRE);
    r += __atomic_fetch_nand(&g32, 3, __ATOMIC_SEQ_CST);
    r += __atomic_exchange_n(&g32, 77, __ATOMIC_SEQ_CST);
    int e = 77;
    int ok = __atomic_compare_exchange_n(&g32, &e, -9, 0, __ATOMIC_SEQ_CST, __ATOMIC_RELAXED);
    int e2 = 1;
    int ok2 = __atomic_compare_exchange_n(&g32, &e2, 11, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE);
    r += ok * 3 + ok2 * 5 + e2 + g32;
    __atomic_store_n(&g64, 0x100000000L, __ATOMIC_RELEASE);
    r += (int)(__atomic_fetch_add(&g64, 5, __ATOMIC_SEQ_CST) >> 32);
    long e64 = 0x100000005L;
    r += __atomic_compare_exchange_n(&g64, &e64, 4, 1, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST);
    r += (int)g64;
    r += (int)__atomic_fetch_nand(&g64, 6, __ATOMIC_RELAXED);
    __atomic_store_n(&g8, 200, __ATOMIC_RELEASE);
    __atomic_store_n(&g16, 40000, __ATOMIC_SEQ_CST);
    r += __atomic_load_n(&g8, __ATOMIC_SEQ_CST) + __atomic_load_n(&g16, __ATOMIC_ACQUIRE);
    __atomic_store_n(&gp, &g32, __ATOMIC_SEQ_CST);
    r += __atomic_load_n(&gp, __ATOMIC_SEQ_CST) == &g32;
    __sync_synchronize();
    __atomic_thread_fence(__ATOMIC_ACQUIRE);
    __asm__ volatile("" ::: "memory");
    r += __sync_fetch_and_add(&g32, 4) + __sync_val_compare_and_swap(&g32, 13, 20) + __sync_lock_test_and_set(&g32, 2);
    return r & 0xff;
}
