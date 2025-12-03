#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
#include <sys/types.h>
#include <sys/wait.h>

static void dump_environ(const char *path)
{
    char buf[64];
    int fd = open(path, O_RDONLY);
    if (fd < 0) {                       /* 预期对不存在 PID 会进这里 */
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

    /* 1. 自己 */
    dump_environ("/proc/self/environ");

    /* 2. 子进程 */
    pid_t pid = fork();
    if (pid < 0) {
        perror("fork");
        return 1;
    }
    if (pid == 0) {
        sleep(2);
        return 0;
    }
    char path[64];
    snprintf(path, sizeof(path), "/proc/%d/environ", pid);
    dump_environ(path);
    wait(NULL);

    /* 3. 测试不存在的 PID */
    printf("===  testing non-existent PID  ===\n");
    dump_environ("/proc/9999/environ");

    return 0;
}