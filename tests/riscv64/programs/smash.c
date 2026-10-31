/* An overrun of a local array, which the stack protector must catch. */
extern void *memset(void *, int, unsigned long);
__attribute__((noinline)) static void smash(char *p, int n) { for (int i = 0; i < n; i++) p[i] = (char)0x41; }
int main(int argc, char **argv) {
    char buf[16];
    smash(buf, 16 + 8 * argc * 8);   /* overruns by 64 bytes with no arguments... */
    return buf[3];
}
