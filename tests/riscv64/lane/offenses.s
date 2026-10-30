# Each marked instruction is an ISA audit offense (docs/design/riscv64-linux.md,
# Section 5.6). The unit has no main, so its case does not link.
	.option	norvc
	.text
	.globl	offenses
	.type	offenses, @function
offenses:
	addi	a0, a0, 1
	.insn	0x0505				# a 16-bit word despite .option norvc
	.option	push
	.option	arch, +zbb
	clz	a0, a0				# Zbb
	.option	arch, +v
	vsetvli	t0, a0, e32, m1, ta, ma		# RVV
	.option	pop
	ret
	.size	offenses, .-offenses
	.section	.note.GNU-stack, "", @progbits
