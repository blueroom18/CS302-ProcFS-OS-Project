// SPDX-License-Identifier: MIT
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
#include <sys/types.h>
#include <sys/wait.h>

static void dump_cmdline(const char *path)
{
    char buf[64];
    int fd = open(path, O_RDONLY);
    if (fd < 0) {
        perror(path);
        return;
    }
    printf("======== %s ========\n", path);
    ssize_t n;
    while ((n = read(fd, buf, sizeof(buf))) > 0) {
        for (ssize_t i = 0; i < n; ++i)
            putchar(buf[i] ? buf[i] : '\n');
    }
    if (n < 0) perror("read");
    close(fd);
}

int main(void)
{
    setvbuf(stdout, NULL, _IONBF, 0);

    /* 1. self */
    dump_cmdline("/proc/self/cmdline");

    /* 2. child */
    pid_t pid = fork();
    if (pid < 0) {
        perror("fork");
        return 1;
    }
    if (pid == 0) {
        /* child: sleep a bit and exit */
        sleep(2);
        return 0;
    }
    char path[64];
    snprintf(path, sizeof(path), "/proc/%d/cmdline", (int)pid);
    dump_cmdline(path);
    wait(NULL);

    /* 3. nonexistent pid */
    printf("===  testing non-existent PID  ===\n");
    dump_cmdline("/proc/9999/cmdline");

    return 0;
}
