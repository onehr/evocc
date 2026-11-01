# Sourced as root in the lane container (tools/ladder/riscv64_direct.py), with
# this directory at /opt/lane. The amd64 image runs x86-64 programs under
# Rosetta, so a configure probe, a recipe or a test that starts what it built
# needs no emulator setup. EvoCC is the static Linux ARM64 build, which the
# kernel of the container runs without Rosetta.
#
# 1. EvoCC has no sealed tools inside the container: it assembles and links
#    with the GCC 14 of the image.
export EVOCC_AS=gcc-14 EVOCC_CC=gcc-14
# 2. Shims for what a suite needs from the image. Each is named on the command
#    line of the lane that needs it.
for shim in $LANE_SHIMS; do
    case $shim in
    errno)
        # Rosetta has no clone3, as qemu-user has none: glibc leaves errno at
        # ENOSYS after system and popen, and files.lua of Lua fails on that with
        # GCC as well. The shim of the RISC-V64 lane restores errno.
        gcc-14 -shared -fPIC -O2 -o /usr/lib/x86_64-linux-gnu/libqemu-errno.so /opt/ladder/riscv64_root/errno_shim.c -ldl || return 1
        echo libqemu-errno.so > /etc/ld.so.preload
        ;;
    readline)
        # Lua opens libreadline.so by its development name; the image has the
        # runtime library only. The AArch64 rung does the same with LD_LIBRARY_PATH.
        ln -sf /lib/x86_64-linux-gnu/libreadline.so.8 /usr/lib/x86_64-linux-gnu/libreadline.so || return 1
        ;;
    *)
        echo "unknown shim: $shim" >&2
        return 1
        ;;
    esac
done
