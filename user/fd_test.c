#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <sys/types.h>
#include <sys/wait.h>

static void dump_fd_target(const char *path)
{
    char buf[256];
    int fd = open(path, O_RDONLY);
    if (fd < 0) {
        perror(path);
        return;
    }
    printf("======== %s ========\n", path);
    ssize_t n;
    while ((n = read(fd, buf, sizeof(buf)-1)) > 0) {
        buf[n] = '\0';
        printf("%s\n", buf);
    }
    if (n < 0) perror("read");
    close(fd);
}

static void try_list_fds(int max_fd)
{
    char path[128];
    for (int fd = 0; fd <= max_fd; ++fd) {
        snprintf(path, sizeof(path), "/proc/self/fd/%d", fd);
        dump_fd_target(path);
    }
}

int main(void)
{
    setvbuf(stdout, NULL, _IONBF, 0);

    printf("Opening /proc/version -> fd_file\n");
    int fd_file = open("/proc/version", O_RDONLY);
    if (fd_file < 0) {
        perror("open /proc/version");
    } else {
        printf("got fd %d for /proc/version\n", fd_file);
    }

    printf("Creating three pipes\n");
    int pipes[3][2];
    for (int i = 0; i < 3; ++i) {
        if (pipe(pipes[i]) < 0) {
            perror("pipe");
        } else {
            printf("pipe %d fds: read=%d write=%d\n", i+1, pipes[i][0], pipes[i][1]);
        }
    }

    printf("Listing /proc/self/fd for fds 0..16:\n");
    try_list_fds(16);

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

    /* parent: inspect child's fd for the opened file and pipe read end */
    char child_path[128];
    snprintf(child_path, sizeof(child_path), "/proc/%d/fd/%d", (int)pid, fd_file);
    printf("Parent: reading child's fd entry for fd %d:\n", fd_file);
    dump_fd_target(child_path);

    snprintf(child_path, sizeof(child_path), "/proc/%d/fd/%d", (int)pid, pipes[0][0]);
    printf("Parent: reading child's fd entry for pipe read end %d:\n", pipes[0][0]);
    dump_fd_target(child_path);

    /* also inspect second and third pipes in parent */
    for (int i = 1; i < 3; ++i) {
        snprintf(child_path, sizeof(child_path), "/proc/%d/fd/%d", (int)pid, pipes[i][0]);
        printf("Parent: reading child's fd entry for pipe %d read end %d:\n", i+1, pipes[i][0]);
        dump_fd_target(child_path);
    }

    wait(NULL);

    if (fd_file >= 0) close(fd_file);
    for (int i = 0; i < 3; ++i) {
        if (pipes[i][0] >= 0) close(pipes[i][0]);
        if (pipes[i][1] >= 0) close(pipes[i][1]);
    }

    return 0;
}
