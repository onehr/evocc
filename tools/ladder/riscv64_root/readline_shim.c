/* The container has no RISC-V libreadline. Lua 5.5 opens libreadline.so when
 * it starts its interpreter and warns when it cannot, and its test suite
 * requires that start to print no warning. This stand-in has the two symbols
 * that lua.c looks up and reads a line from standard input. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

const char *rl_readline_name;

char *readline(const char *prompt)
{
    char *line = NULL;
    size_t size = 0;
    fputs(prompt, stdout);
    fflush(stdout);
    if (getline(&line, &size, stdin) < 0) {
        free(line);
        return NULL;
    }
    size = strlen(line);
    if (size > 0 && line[size - 1] == '\n')
        line[size - 1] = 0;
    return line;
}

void add_history(const char *line) { (void)line; }
