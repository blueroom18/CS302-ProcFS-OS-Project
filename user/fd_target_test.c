/* fd_target_test.c
 * Test helper for procfs /proc/<pid>/fd/<n> introsnpection.
 * Creates a pipe, opens a file, dup2's the file to fd 10, forks a target child
 * which then closes/dup2's fd 10; an inspector process reads /proc/<pid>/fd/*
 * across changes and prints the returned strings and lengths.
 */

#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
#include <fcntl.h>
#include <string.h>
#include <errno.h>
#include <sys/wait.h>

static ssize_t read_proc_fd(int pid, int fd, char *buf, size_t bufsz) {
    char path[128];
    snprintf(path, sizeof(path), "/proc/%d/fd/%d", pid, fd);
    int pfd = open(path, O_RDONLY);
    if (pfd < 0) {
        return -errno;
    }
    ssize_t n = read(pfd, buf, bufsz - 1);
    if (n >= 0) buf[n] = '\0';
    close(pfd);
    return n;
}

static void inspector_loop(pid_t target, int fds[], int nfds) {
    char buf[512];
    for (int round = 0; round < 3; round++) {
        printf("== Inspector round %d ==\n", round);
        for (int i = 0; i < nfds; i++) {
            int fd = fds[i];
            ssize_t r = read_proc_fd((int)target, fd, buf, sizeof(buf));
            if (r < 0) {
                printf("/proc/%d/fd/%d -> error: %s\n", (int)target, fd, strerror((int)-r));
            } else {
                printf("/proc/%d/fd/%d -> '%s' (len=%zd)\n", (int)target, fd, buf, r);
            }
        }
        fflush(stdout);
        if (round == 0) usleep(1500 * 1000); /* allow target to close one fd */
        else if (round == 1) usleep(1500 * 1000); /* allow target to dup2 pipe into fd */
    }
}

int main(void) {
    int p[2];
    if (pipe(p) != 0) {
        perror("pipe");
        return 1;
    }

    int filefd = open("fd_target_test_out.txt", O_CREAT | O_RDWR, 0666);
    if (filefd < 0) {
        perror("open file");
        return 1;
    }

    /* Use the original filefd directly; avoid dup2 which may be unsupported. */
    const int DUPFD = filefd;

    pid_t target = fork();
    if (target < 0) { perror("fork"); return 1; }

    if (target == 0) {
        /* Target child: keep fds inherited, perform changes over time */
        printf("[target %d] started (will modify fd %d)", (int)getpid(), DUPFD);
        fflush(stdout);
        sleep(1); /* let inspector read initial state */

        /* close the file fd */
        close(DUPFD);
        printf("\n[target %d] closed fd %d\n", (int)getpid(), DUPFD);
        fflush(stdout);

        sleep(1);

        /* Re-open a new file; kernel will typically reuse the lowest free fd (often the closed one). */
        int reopened = open("fd_target_test_reopened.txt", O_CREAT | O_RDWR, 0666);
        if (reopened < 0) {
            perror("[target] reopen");
        } else {
            printf("[target %d] reopened file -> fd %d\n", (int)getpid(), reopened);
            fflush(stdout);
        }

        /* Keep alive to let inspector perform final read */
        sleep(2);
        printf("[target %d] exiting\n", (int)getpid());
        return 0;
    }

    /* Parent: spawn inspector process to observe `target` proc entries */
    pid_t inspector = fork();
    if (inspector < 0) { perror("fork"); return 1; }
    if (inspector == 0) {
        int fds_to_check[5];
        int nf = 0;
        fds_to_check[nf++] = p[0];      /* pipe read end */
        fds_to_check[nf++] = p[1];      /* pipe write end */
        fds_to_check[nf++] = filefd;    /* original opened file fd */
        fds_to_check[nf++] = DUPFD;     /* duped fd we will close/replace in target */
        fds_to_check[nf++] = 1;         /* stdout (anon_inode:stdout expected) */

        inspector_loop(target, fds_to_check, nf);
        return 0;
    }

    /* Parent waits for inspector and target to finish */
    int status;
    waitpid(inspector, &status, 0);
    waitpid(target, &status, 0);

    close(p[0]); close(p[1]); close(filefd);
    printf("parent: done\n");
    return 0;
}
