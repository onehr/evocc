/* Globals, string data, a pointer and function-pointer tables with relocations,
 * a zero-filled array, a symbol that GCC defines, a hidden object and an
 * undefined weak function. The address of each is a PC-relative pair or a GOT
 * load. */
int counter = 5;
static int table[4] = {1, 2, 3, 4};
const char msg[] = "hello";
int *ptr = &counter;
long wide = 0x123456789abcdef0L;
int zero_init[100];
typedef int (*fn)(int);
static int twice(int x) { return 2 * x; }
int thrice(int x) { return 3 * x; }
fn table_fn[2] = { twice, thrice };
extern int external_counter;
extern int absent(void) __attribute__((weak));
__attribute__((visibility("hidden"))) int hidden_value = 9;
int bump(void) { return ++counter; }
int main(void) {
    int s = 0;
    for (int i = 0; i < 4; i++) s += table[i];
    s += msg[1];
    s += *ptr;
    s += table_fn[0](3) + table_fn[1](4);
    s += wide == 0x123456789abcdef0L;
    zero_init[99] = 7; s += zero_init[99] + zero_init[0];
    s += bump();
    s += external_counter;
    s += hidden_value + (absent == 0);
    return s & 0xff;
}
