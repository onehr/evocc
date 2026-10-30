# main stops at ebreak. QEMU reports SIGTRAP, which a shell shows as
# status 133 (docs/design/riscv64-linux.md, Section 3.12).
	.option	norvc
	.text
	.globl	main
	.type	main, @function
main:
	li	t0, 3004
	ebreak
	li	a0, 0
	ret
	.size	main, .-main
	.section	.note.GNU-stack, "", @progbits
