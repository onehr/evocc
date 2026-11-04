/* The asm goto forms of M6c. One function holds each form, and main takes the
 * fallthrough and each label of every form. The template of each form is
 * written once for each instruction set. */
#include <stdio.h>

#if defined(__x86_64__)
#define JNZ(op, label) "testl " op ", " op "\n\tjnz " label
#define JEQ(a, b, label) "cmpl " b ", " a "\n\tje " label
#define JMP(label) "jmp " label
#define SET(op, n) "movl $" #n ", " op
#define ADD(op, n) "addl $" #n ", " op
#define SUB(op, n) "subl $" #n ", " op
#define MOVI(dst, imm) "movl " imm ", " dst
#define STORE(val, ptr) "movl " val ", (" ptr ")"
#define MOVE(dst, src) "movq " src ", " dst
#define LOADM(dst, mem) "movl " mem ", " dst
#define STOREM(val, mem) "movl " val ", " mem
#define NOP "nop"
#define SCRATCH "rcx"
#define SAVED "rbx"
#define FIXED "rsi"
#define JNZQ(op, label) "testq " op ", " op "\n\tjnz " label
#define ADDQ(op, n) "addq $" #n ", " op
#define FREG "x"
#define FOP(n) "%" #n
#define FMOVE(dst, src) "movaps " src ", " dst
#elif defined(__riscv)
#define JNZ(op, label) "bnez " op ", " label
#define JEQ(a, b, label) "beq " a ", " b ", " label
#define JMP(label) "j " label
#define SET(op, n) "li " op ", " #n
#define ADD(op, n) "addiw " op ", " op ", " #n
#define SUB(op, n) "addiw " op ", " op ", -" #n
#define MOVI(dst, imm) "li " dst ", " imm
#define STORE(val, ptr) "sw " val ", 0(" ptr ")"
#define MOVE(dst, src) "mv " dst ", " src
#define LOADM(dst, mem) "lw " dst ", " mem
#define STOREM(val, mem) "sw " val ", " mem
#define NOP "nop"
#define SCRATCH "t2"
#define SAVED "s2"
#define FIXED "a5"
#define JNZQ(op, label) "bnez " op ", " label
#define ADDQ(op, n) "addi " op ", " op ", " #n
#define FREG "f"
#define FOP(n) "%" #n
#define FMOVE(dst, src) "fmv.d " dst ", " src
#else
#define JNZ(op, label) "cbnz " op ", " label
#define JEQ(a, b, label) "cmp " a ", " b "\n\tb.eq " label
#define JMP(label) "b " label
#define SET(op, n) "mov " op ", #" #n
#define ADD(op, n) "add " op ", " op ", #" #n
#define SUB(op, n) "sub " op ", " op ", #" #n
#define MOVI(dst, imm) "mov " dst ", " imm
#define STORE(val, ptr) "str " val ", [" ptr "]"
#define MOVE(dst, src) "mov " dst ", " src
#define LOADM(dst, mem) "ldr " dst ", " mem
#define STOREM(val, mem) "str " val ", " mem
#define NOP "nop"
#define SCRATCH "x9"
#define SAVED "x19"
#define FIXED "x9"
#define JNZQ(op, label) "cbnz " op ", " label
#define ADDQ(op, n) "add " op ", " op ", #" #n
#define FREG "w"
#define FOP(n) "%d" #n
#define FMOVE(dst, src) "fmov " dst ", " src
#endif

/* FORM by_name: a label by name, one input */
__attribute__((noinline)) int by_name(int n) { __asm__ goto(JNZ("%0", "%l[hit]") : : "r"(n) : : hit); return 10; hit: return 11; }
/* FORM by_number: a label by number, after the inputs */
__attribute__((noinline)) int by_number(int n) { __asm__ goto(JNZ("%0", "%l1") : : "r"(n) : : hit); return 20; hit: return 21; }
/* FORM named_input: a named input operand */
__attribute__((noinline)) int named_input(int n) { __asm__ goto(JNZ("%[v]", "%l[hit]") : : [v] "r"(n) : : hit); return 30; hit: return 31; }
/* FORM no_operand: no operand, an unconditional jump */
__attribute__((noinline)) int no_operand(int n) { if (n) __asm__ goto(JMP("%l[hit]") : : : : hit); return 40; hit: return 41; }
/* FORM two_labels_names: the fallthrough and two labels, by name */
__attribute__((noinline)) int two_labels_names(int n) {
    int one = 1, two = 2;
    __asm__ goto(JEQ("%0", "%1", "%l[is_one]") "\n\t" JEQ("%0", "%2", "%l[is_two]") : : "r"(n), "r"(one), "r"(two) : "cc" : is_one, is_two);
    return 50;
is_one: return 51;
is_two: return 52;
}
/* FORM two_labels_numbers: the same by number, after three inputs */
__attribute__((noinline)) int two_labels_numbers(int n) {
    int one = 1, two = 2;
    __asm__ goto(JEQ("%0", "%1", "%l3") "\n\t" JEQ("%0", "%2", "%l4") : : "r"(n), "r"(one), "r"(two) : "cc" : is_one, is_two);
    return 60;
is_one: return 61;
is_two: return 62;
}
/* FORM four_labels: the fallthrough and four labels, listed out of order */
__attribute__((noinline)) int four_labels(int n) {
    int a = 1, b = 2, c = 3, d = 4;
    __asm__ goto(JEQ("%0", "%1", "%l[la]") "\n\t" JEQ("%0", "%2", "%l[lb]") "\n\t" JEQ("%0", "%3", "%l[lc]") "\n\t" JEQ("%0", "%4", "%l[ld]")
                 : : "r"(n), "r"(a), "r"(b), "r"(c), "r"(d) : "cc" : ld, lc, lb, la);
    return 70;
la: return 71;
lb: return 72;
lc: return 73;
ld: return 74;
}
/* FORM out_write_first: an output written before the branch, read on both paths */
__attribute__((noinline)) int out_write_first(int n) {
    int y;
    __asm__ goto(SET("%0", 7) "\n\t" JNZ("%1", "%l[hit]") : "=&r"(y) : "r"(n) : : hit);
    return y + 100;
hit: return y + 200;
}
/* FORM out_fall_only: an output written on the fallthrough path only, read there */
__attribute__((noinline)) int out_fall_only(int n) {
    int y = 0;
    __asm__ goto(JNZ("%1", "%l[hit]") "\n\t" SET("%0", 9) : "+r"(y) : "r"(n) : : hit);
    return y + 300;
hit: return y + 400;
}
/* FORM out_readwrite: a read-write output */
__attribute__((noinline)) int out_readwrite(int n) {
    int y = n;
    __asm__ goto(SUB("%0", 5) "\n\t" JNZ("%0", "%l2") : "+r"(y) : : : hit);
    return y + 500;
hit: return y + 600;
}
/* FORM out_tied: an input tied to an output */
__attribute__((noinline)) int out_tied(int n) {
    int y;
    __asm__ goto(SUB("%0", 3) "\n\t" JNZ("%0", "%l[hit]") : "=r"(y) : "0"(n) : : hit);
    return y + 700;
hit: return y + 800;
}
/* FORM out_two: two outputs */
__attribute__((noinline)) int out_two(int n) {
    int y, z;
    __asm__ goto(SET("%0", 2) "\n\t" SET("%1", 3) "\n\t" JNZ("%2", "%l[hit]") : "=&r"(y), "=&r"(z) : "r"(n) : : hit);
    return y * 10 + z;
hit: return y * 100 + z;
}
/* FORM out_named: named outputs, and a label number after outputs and inputs */
__attribute__((noinline)) int out_named(int n) {
    int y;
    __asm__ goto(SET("%[out]", 8) "\n\t" JNZ("%[in]", "%l2") : [out] "=&r"(y) : [in] "r"(n) : : hit);
    return y + 900;
hit: return y + 1000;
}
/* FORM mem_operands: a memory output and a memory input */
__attribute__((noinline)) int mem_operands(int n) {
    int in = n, out = 0, t;
    __asm__ goto(LOADM("%0", "%2") "\n\t" STOREM("%0", "%1") "\n\t" JNZ("%0", "%l[hit]") : "=&r"(t), "=m"(out) : "m"(in) : : hit);
    return out + 1100;
hit: return out + 1200;
}
/* FORM immediate: an immediate input in the template */
__attribute__((noinline)) int immediate(int n) {
    int y;
    __asm__ goto(MOVI("%0", "%2") "\n\t" JNZ("%1", "%l[hit]") : "=&r"(y) : "r"(n), "i"(41) : : hit);
    return y + 1300;
hit: return y + 1400;
}
/* FORM clobber_memory: the asm stores, and the C code reads the cell again */
__attribute__((noinline)) int clobber_memory(int *p, int v) {
    *p = 1;
    __asm__ goto(STORE("%1", "%0") "\n\t" JNZ("%1", "%l[hit]") : : "r"(p), "r"(v) : "memory" : hit);
    return *p + 1500;
hit: return *p + 1600;
}
/* FORM clobber_cc: a compare result lives across the asm */
__attribute__((noinline)) int clobber_cc(int a, int b, int n) {
    int lt = a < b;
    __asm__ goto(JNZ("%0", "%l[hit]") : : "r"(n) : "cc" : hit);
    return lt ? 1701 : 1702;
hit: return lt ? 1703 : 1704;
}
/* FORM clobber_register: a register clobber with many live values */
__attribute__((noinline)) int clobber_register(int n) {
    int a = n + 1, b = n + 2, c = n + 3, d = n + 4, e = n + 5, f = n + 6, g = n + 7, h = n + 8, i = n + 9, j = n + 10;
    __asm__ goto(JNZ("%0", "%l[hit]") : : "r"(n) : SCRATCH, "memory", "cc" : hit);
    return a + b + c + d + e + f + g + h + i + j;
hit: return (a - b) + (c - d) + (e - f) + (g - h) + (i - j) + 1800;
}
/* FORM label_is_fallthrough: the label is the statement after the asm */
__attribute__((noinline)) int label_is_fallthrough(int n) {
    int y = 1;
    __asm__ goto(JNZ("%1", "%l[next]") "\n\t" SET("%0", 2) : "+r"(y) : "r"(n) : : next);
next:
    return y + 1900;
}
/* FORM loop_back: the label is at the head of a loop */
__attribute__((noinline)) int loop_back(int n) {
    int s = 0;
top:
    s += 3;
    n -= 1;
    __asm__ goto(JNZ("%0", "%l[top]") : : "r"(n) : : top);
    return s + 2000;
}
/* FORM loop_exit: the label leaves a loop */
__attribute__((noinline)) int loop_exit(int n, int limit) {
    int acc = 0;
    for (int i = 0; i < n; i++) {
        acc += i;
        __asm__ goto(JEQ("%0", "%1", "%l[done]") : : "r"(i), "r"(limit) : "cc" : done);
    }
    return acc + 2100;
done:
    return acc + 2200;
}
/* FORM loop_carried: outputs carried round a loop */
__attribute__((noinline)) int loop_carried(int n) {
    int s = 0, t = 1;
    for (int i = 0; i < n; i++) {
        __asm__ goto(ADD("%0", 2) "\n\t" JNZ("%1", "%l[skip]") : "+r"(t) : "r"(i) : : skip);
        s += t;
        continue;
    skip:
        s += 10 * t;
    }
    return s + t;
}
/* FORM many_live: more values than registers live across the asm */
__attribute__((noinline)) int many_live(int n) {
    int v0 = n, v1 = n + 1, v2 = n + 2, v3 = n + 3, v4 = n + 4, v5 = n + 5, v6 = n + 6, v7 = n + 7, v8 = n + 8, v9 = n + 9, v10 = n + 10,
        v11 = n + 11, v12 = n + 12, v13 = n + 13, v14 = n + 14, v15 = n + 15, v16 = n + 16, v17 = n + 17, v18 = n + 18, v19 = n + 19;
    __asm__ goto(JNZ("%0", "%l[hit]") : : "r"(n) : : hit);
    return v0 + v1 * 2 + v2 * 3 + v3 * 4 + v4 * 5 + v5 * 6 + v6 * 7 + v7 * 8 + v8 * 9 + v9 * 10 + v10 * 11 + v11 * 12 + v12 * 13 + v13 * 14
           + v14 * 15 + v15 * 16 + v16 * 17 + v17 * 18 + v18 * 19 + v19 * 20;
hit:
    return v19 + v18 * 2 + v17 * 3 + v16 * 4 + v15 * 5 + v14 * 6 + v13 * 7 + v12 * 8 + v11 * 9 + v10 * 10 + v9 * 11 + v8 * 12 + v7 * 13
           + v6 * 14 + v5 * 15 + v4 * 16 + v3 * 17 + v2 * 18 + v1 * 19 + v0 * 20;
}
/* FORM qualifiers: volatile and goto in either order, and __asm__ spellings */
__attribute__((noinline)) int qualifiers(int n) {
    __asm__ volatile goto(JNZ("%0", "%l[first]") : : "r"(n) : : first);
    __asm__ goto volatile(JNZ("%0", "%l[second]") : : "r"(n - 1) : : second);
    return 2300;
first: return 2301;
second: return 2302;
}
/* FORM inlined: the form inlined twice into one caller */
static inline __attribute__((always_inline)) int probe(int n) { __asm__ goto(JNZ("%0", "%l[yes]") : : "r"(n) : : yes); return 0; yes: return 1; }
__attribute__((noinline)) int inlined(int a, int b) { return 2400 + probe(a) * 10 + probe(b); }
/* FORM in_switch: the asm in the arm of a switch */
__attribute__((noinline)) int in_switch(int k, int n) {
    switch (k) {
    case 0: return 2500;
    case 1:
        __asm__ goto(JNZ("%0", "%l[hit]") : : "r"(n) : : hit);
        return 2501;
    default: return 2502;
    }
hit: return 2503;
}
/* FORM clobber_saved: a callee-saved register is clobbered while values live across the asm */
__attribute__((noinline)) int clobber_saved(int n) {
    int a = n + 1, b = n + 2, c = n + 3;
    __asm__ goto(JNZ("%0", "%l[hit]") : : "r"(n) : SAVED, "memory" : hit);
    return a * b + c;
hit: return a + b * c;
}
/* FORM fixed_register: an input and an output in the registers that a variable names */
__attribute__((noinline)) int fixed_register(int n) {
    register int in __asm__(FIXED) = n;
    register int out __asm__(FIXED);
    __asm__ goto(JNZ("%1", "%l[hit]") "\n\t" SET("%0", 6) : "=r"(out) : "r"(in) : : hit);
    return out + 2800;
hit: return n + 2900;
}
/* FORM dynamic_frame: the asm in a function whose frame grows */
__attribute__((noinline)) int dynamic_frame(int n) {
    int *p = __builtin_alloca(sizeof(int) * (n + 4));
    p[0] = n;
    p[n + 3] = 7;
    __asm__ goto(JNZ("%0", "%l[hit]") : : "r"(n) : : hit);
    return p[0] + p[n + 3] + 3000;
hit: return p[0] + p[n + 3] + 3100;
}
/* FORM address_taken: a label that is the target of the asm and of a computed goto */
__attribute__((noinline)) int address_taken(int n) {
    void *where = &&hit;
    __asm__ goto(JNZ("%0", "%l[hit]") : : "r"(n) : : hit);
    if (n == 0) goto *where;
    return 3200;
hit: return 3201 + (n == 0);
}
/* FORM float_output: a double output that crosses the edges */
__attribute__((noinline)) double float_output(double d, int n) {
    double y;
    __asm__ goto(FMOVE(FOP(0), FOP(1)) "\n\t" JNZ("%2", "%l[hit]") : "=&" FREG(y) : FREG(d), "r"(n) : : hit);
    return y + 0.5;
hit: return y + 100.25;
}
/* FORM many_outputs: six outputs cross the edges and meet a loop */
__attribute__((noinline)) int many_outputs(int n) {
    int a, b, c, d, e, f, sum = 0;
    for (int i = 0; i < 2; i++) {
        __asm__ goto(SET("%0", 1) "\n\t" SET("%1", 2) "\n\t" SET("%2", 3) "\n\t" SET("%3", 4) "\n\t" SET("%4", 5) "\n\t" SET("%5", 6) "\n\t" JNZ("%6", "%l[hit]")
                     : "=&r"(a), "=&r"(b), "=&r"(c), "=&r"(d), "=&r"(e), "=&r"(f) : "r"(n + i) : : hit);
        sum += a + 2 * b + 3 * c + 4 * d + 5 * e + 6 * f;
        continue;
    hit:
        sum += 10 * (a + b + c + d + e + f);
    }
    return sum + 3300;
}
/* FORM nested_exit: the label leaves two loops */
__attribute__((noinline)) int nested_exit(int n, int m) {
    int count = 0;
    for (int i = 0; i < n; i++)
        for (int j = 0; j < n; j++) {
            count++;
            __asm__ goto(JEQ("%0", "%1", "%l[out]") : : "r"(i * n + j), "r"(m) : "cc" : out);
        }
    return count + 3400;
out:
    return count + 3500;
}
/* FORM pointer_output: a pointer output crosses the edge */
__attribute__((noinline)) int pointer_output(int *p, int *q, int n) {
    int *r;
    __asm__ goto(MOVE("%0", "%1") "\n\t" JNZ("%2", "%l[hit]") : "=&r"(r) : "r"(p), "r"(n) : : hit);
    return *r + 3600;
hit: return *r + 3700;
}
/* FORM long_values: 64-bit operands and outputs */
__attribute__((noinline)) long long_values(long n) {
    long y = n;
    __asm__ goto(JNZQ("%1", "%l[hit]") "\n\t" ADDQ("%0", 3) : "+&r"(y) : "r"(n) : : hit);
    return y + 3800L;
hit: return y * 1000000L + 3900L;
}
/* FORM static_key: a template that never branches, with the label in a table */
__attribute__((noinline)) int static_key(int n) {
    __asm__ goto(NOP "\n\t.pushsection goto_keys, \"aw\"\n\t.balign 8\n\t.quad %l[yes]\n\t.popsection" : : : : yes);
    return n + 2600;
yes: return n + 2700;
}
extern long __start_goto_keys[], __stop_goto_keys[];

/* MAIN */
int main(void) {
    int cell = 0;
    printf("by_name %d %d\n", by_name(0), by_name(5));
    printf("by_number %d %d\n", by_number(0), by_number(5));
    printf("named_input %d %d\n", named_input(0), named_input(5));
    printf("no_operand %d %d\n", no_operand(0), no_operand(1));
    printf("two_labels_names %d %d %d\n", two_labels_names(0), two_labels_names(1), two_labels_names(2));
    printf("two_labels_numbers %d %d %d\n", two_labels_numbers(0), two_labels_numbers(1), two_labels_numbers(2));
    printf("four_labels %d %d %d %d %d\n", four_labels(0), four_labels(1), four_labels(2), four_labels(3), four_labels(4));
    printf("out_write_first %d %d\n", out_write_first(0), out_write_first(1));
    printf("out_fall_only %d %d\n", out_fall_only(0), out_fall_only(1));
    printf("out_readwrite %d %d\n", out_readwrite(5), out_readwrite(7));
    printf("out_tied %d %d\n", out_tied(3), out_tied(4));
    printf("out_two %d %d\n", out_two(0), out_two(1));
    printf("out_named %d %d\n", out_named(0), out_named(1));
    printf("mem_operands %d %d\n", mem_operands(0), mem_operands(5));
    printf("immediate %d %d\n", immediate(0), immediate(1));
    printf("clobber_memory %d %d\n", clobber_memory(&cell, 0), clobber_memory(&cell, 7));
    printf("clobber_cc %d %d %d %d\n", clobber_cc(1, 2, 0), clobber_cc(2, 1, 0), clobber_cc(1, 2, 1), clobber_cc(2, 1, 1));
    printf("clobber_register %d %d\n", clobber_register(0), clobber_register(3));
    printf("label_is_fallthrough %d %d\n", label_is_fallthrough(0), label_is_fallthrough(1));
    printf("loop_back %d %d\n", loop_back(1), loop_back(4));
    printf("loop_exit %d %d\n", loop_exit(3, 9), loop_exit(5, 3));
    printf("loop_carried %d %d %d\n", loop_carried(0), loop_carried(1), loop_carried(5));
    printf("many_live %d %d\n", many_live(0), many_live(3));
    printf("qualifiers %d %d %d\n", qualifiers(0), qualifiers(1), qualifiers(2));
    printf("inlined %d %d %d %d\n", inlined(0, 0), inlined(1, 0), inlined(0, 1), inlined(1, 1));
    printf("in_switch %d %d %d %d\n", in_switch(0, 1), in_switch(1, 0), in_switch(1, 1), in_switch(2, 1));
    printf("clobber_saved %d %d\n", clobber_saved(0), clobber_saved(2));
    printf("fixed_register %d %d\n", fixed_register(0), fixed_register(5));
    printf("dynamic_frame %d %d\n", dynamic_frame(0), dynamic_frame(3));
    printf("address_taken %d %d\n", address_taken(0), address_taken(4));
    printf("float_output %.2f %.2f\n", float_output(1.5, 0), float_output(2.5, 1));
    printf("many_outputs %d %d\n", many_outputs(0), many_outputs(5));
    printf("nested_exit %d %d %d\n", nested_exit(3, 99), nested_exit(3, 4), nested_exit(4, 0));
    {
        int u = 11, v = 22;
        printf("pointer_output %d %d\n", pointer_output(&u, &v, 0), pointer_output(&u, &v, 1));
    }
    printf("long_values %ld %ld\n", long_values(0), long_values(2));
    printf("static_key %d %d keys=%ld in_function=%d\n", static_key(0), static_key(1), (long)(__stop_goto_keys - __start_goto_keys),
           __start_goto_keys[0] >= (long)static_key && __start_goto_keys[0] < (long)static_key + 4096);
    return 0;
}
