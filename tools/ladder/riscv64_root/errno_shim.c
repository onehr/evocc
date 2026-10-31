/* qemu-user 10.0 has no clone3. glibc probes it before every posix_spawn and
 * leaves errno at ENOSYS when the process starts by the fallback, which a
 * kernel with clone3 does not do. A program that tests errno after system or
 * popen, such as the Lua test suite, then reads an error that no call made.
 * This preload restores errno after the calls that start a process. It is
 * built for both architectures of the container and named by /etc/ld.so.preload,
 * so the shell children of the tests load it too and print nothing. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>

#define KEEP(type, name, params, call)                      \
    type name params                                        \
    {                                                       \
        static type(*next) params;                          \
        if (!next)                                          \
            next = (type(*) params)dlsym(RTLD_NEXT, #name); \
        int saved = errno;                                  \
        type result = next call;                            \
        errno = saved;                                      \
        return result;                                      \
    }

KEEP(int, system, (const char *command), (command))
KEEP(FILE *, popen, (const char *command, const char *mode), (command, mode))
KEEP(int, posix_spawn,
     (pid_t * pid, const char *path, const posix_spawn_file_actions_t *actions,
      const posix_spawnattr_t *attributes, char *const argv[], char *const envp[]),
     (pid, path, actions, attributes, argv, envp))
KEEP(int, posix_spawnp,
     (pid_t * pid, const char *file, const posix_spawn_file_actions_t *actions,
      const posix_spawnattr_t *attributes, char *const argv[], char *const envp[]),
     (pid, file, actions, attributes, argv, envp))
