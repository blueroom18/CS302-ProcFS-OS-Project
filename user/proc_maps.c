#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
#include <sys/types.h>
#include <sys/wait.h>

static void dump_file(const char *path)
{
    char buf[256];
    int fd = open(path, O_RDONLY);
    if (fd < 0) {
        perror(path);
        return;
    }
    printf("======== %s ========\n", path);
    ssize_t n;
    while ((n = read(fd, buf, sizeof(buf))) > 0) {
        write(STDOUT_FILENO, buf, n);
    }
    if (n < 0) perror("read");
    close(fd);
}

int main(void)
{
    setvbuf(stdout, NULL, _IONBF, 0);

    /* 1. self */
    dump_file("/proc/self/maps");
    dump_file("/proc/self/smaps");

    /* 2. child */
    pid_t pid = fork();
    if (pid < 0) {
        perror("fork");
        return 1;
    }
    if (pid == 0) {
        /* child: stay alive for a moment so parent can inspect */
        sleep(2);
        return 0;
    }

    char path[128];
    snprintf(path, sizeof(path), "/proc/%d/maps", pid);
    dump_file(path);
    snprintf(path, sizeof(path), "/proc/%d/smaps", pid);
    dump_file(path);

    wait(NULL);

    /* 3. non-existent PID */
    printf("=== testing non-existent PID ===\n");
    dump_file("/proc/9999/maps");
    dump_file("/proc/9999/smaps");

    return 0;
}
