#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <time.h>
#include <sched.h>
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <string.h>
#include <sys/syscall.h>

struct linux_dirent64 {
    uint64_t       d_ino;
    int64_t        d_off;
    unsigned short d_reclen;
    unsigned char  d_type;
    char           d_name[];
};

static void list_proc(const char *label) {
    char buf[512];
    int fd = open("/proc", O_RDONLY | O_DIRECTORY);
    if (fd < 0) {
        perror("/proc");
        return;
    }

    printf("--- %s: listing /proc ---\n", label);
    while (1) {
        long nread = syscall(SYS_getdents64, fd, buf, sizeof(buf));
        if (nread < 0) {
            if (errno == ENOSYS) {
                fprintf(stderr, "getdents64 not supported by kernel yet\n");
            } else {
                perror("getdents64");
            }
            break;
        }
        if (nread == 0) break;

        for (long bpos = 0; bpos < nread; ) {
            struct linux_dirent64 *d = (struct linux_dirent64 *)(buf + bpos);
            if (strcmp(d->d_name, ".") != 0 && strcmp(d->d_name, "..") != 0) {
                printf("%s\n", d->d_name);
            }
            bpos += d->d_reclen;
        }
    }

    close(fd);
    printf("--- end %s ---\n", label);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    printf("start_five_new_processes: creating 5 child processes that run ~15s\n");

    list_proc("before spawn");

    pid_t pids[5];
    for (int i = 0; i < 5; ++i) {
        pid_t pid = fork();
        if (pid < 0) {
            perror("fork");
            return 1;
        }
        if (pid == 0) {
            printf("child %d pid=%d started\n", i + 1, (int)getpid());

            /* Busy sleep using monotonic clock + sched_yield so the process
             * remains runnable for ~15s on kernels without a sleep syscall. */
            {
                struct timespec t0, now;
                clock_gettime(CLOCK_MONOTONIC, &t0);
                while (1) {
                    clock_gettime(CLOCK_MONOTONIC, &now);
                    long elapsed = now.tv_sec - t0.tv_sec;
                    if (elapsed >= 5) break;
                    sched_yield();
                }
            }

            printf("child %d pid=%d exiting\n", i + 1, (int)getpid());
            return 0;
        }
        pids[i] = pid;
    }

    list_proc("during children");

    for (int i = 0; i < 5; ++i) {
        int status = 0;
        pid_t r = waitpid(pids[i], &status, 0);
        if (r > 0) {
            printf("reaped child pid=%d status=%d\n", (int)r, status);
        }
    }

    list_proc("after children");

    printf("start_five_new_processes: done\n");
    return 0;
}
