# Sourced as root in the lane container (tools/ladder/riscv64_direct.py), with
# this directory at /opt/lane. It lets the container start RISC-V programs as a
# RISC-V Linux host would, so that a configure script, a make recipe or a test
# suite can run what it builds. The programs run under qemu-riscv64 only.
#
# 1. qemu-riscv64 is the binfmt_misc handler of RISC-V64 ELF files. Starting a
#    program, also from a shell that a test starts with an empty environment,
#    runs it in the emulator.
mount -t binfmt_misc binfmt_misc /proc/sys/fs/binfmt_misc || return 1
printf '%s' ':qemu-riscv64:M::\x7fELF\x02\x01\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x02\x00\xf3\x00:\xff\xff\xff\xff\xff\xff\xff\x00\xff\xff\xff\xff\xff\xff\xff\xff\xfe\xff\xff\xff:/usr/bin/qemu-riscv64:OCF' \
    > /proc/sys/fs/binfmt_misc/register || return 1
# 2. The loader and the libraries of the RISC-V root are where the RISC-V loader
#    looks, so that no environment variable is needed to find them.
ln -sf /usr/riscv64-linux-gnu/lib/ld-linux-riscv64-lp64d.so.1 /usr/lib/ld-linux-riscv64-lp64d.so.1
for library in /usr/riscv64-linux-gnu/lib/lib*.so.*; do
    ln -sf "$library" /usr/lib/riscv64-linux-gnu/
done
# 3. Shims for what the emulator lacks, built by the reference compiler. Each
#    is named on the command line of the lane that needs it.
for shim in $LANE_SHIMS; do
    case $shim in
    errno)
        gcc -shared -fPIC -O2 -o /usr/lib/aarch64-linux-gnu/libqemu-errno.so /opt/lane/errno_shim.c -ldl || return 1
        riscv64-linux-gnu-gcc-14 -shared -fPIC -O2 -o /usr/lib/riscv64-linux-gnu/libqemu-errno.so /opt/lane/errno_shim.c -ldl || return 1
        echo libqemu-errno.so > /etc/ld.so.preload
        ;;
    readline)
        riscv64-linux-gnu-gcc-14 -shared -fPIC -O2 -o /usr/lib/riscv64-linux-gnu/libreadline.so /opt/lane/readline_shim.c || return 1
        ;;
    *)
        echo "unknown shim: $shim" >&2
        return 1
        ;;
    esac
done
