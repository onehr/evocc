/* Computed goto with block addresses in static data, and frame and return
 * addresses. */
static int dispatch(int op) {
    static const void *const labels[] = { &&L0, &&L1, &&L2 };
    int acc = 0;
    goto *labels[op % 3];
L0: acc += 1; goto done;
L1: acc += 10; goto done;
L2: acc += 100;
done: return acc;
}
static int local_goto(int n) {
    void *target = n > 3 ? &&big : &&small;
    int r = 0;
    goto *target;
small: r = 1; goto end;
big: r = 2;
end: return r;
}
__attribute__((noinline)) void *ra(void) { return __builtin_return_address(0); }
__attribute__((noinline)) void *fp(void) { return __builtin_frame_address(0); }
__attribute__((noinline)) long walk(void) { return (long)__builtin_frame_address(1); }
static int fill(char *p, int n) { int s = 0; for (int i = 0; i < n; i++) { p[i] = (char)(i * 5); s += p[i]; } return s; }
int main(void) {
    int a = dispatch(0) + dispatch(1) + dispatch(2) + dispatch(5) + local_goto(1) + local_goto(9);
    int ok = (ra() != 0) + (fp() != 0) + (walk() != 0);
    char buf[24];
    int s = fill(buf, 24);
    return (a + ok + s) & 0xff;
}
