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
        if (nread == 0) {
            break;
        }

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

static void busy_sleep(unsigned seconds) {
    struct timespec t0, now;
    clock_gettime(CLOCK_MONOTONIC, &t0);
    while (1) {
        clock_gettime(CLOCK_MONOTONIC, &now);
        if ((now.tv_sec - t0.tv_sec) >= seconds) {
            break;
        }
        sched_yield();
    }
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    printf("start_fifteen_new_processes: creating 15 child processes with grouped runtimes\n");

    list_proc("before spawn");

    static const unsigned durations[] = {15, 12, 9, 6, 3};
    pid_t pids[15];
    for (int i = 0; i < 15; ++i) {
        pid_t pid = fork();
        if (pid < 0) {
            perror("fork");
            return 1;
        }
        if (pid == 0) {
            const unsigned duration = durations[i / 3];
            printf("child %d pid=%d started (runtime=%us)\n", i + 1, (int)getpid(), duration);
            busy_sleep(duration);
            printf("child %d pid=%d exiting\n", i + 1, (int)getpid());
            return 0;
        }
        pids[i] = pid;
    }

    const unsigned checkpoint_interval = 3;
    const unsigned max_duration = durations[0];

    /* Track which children have been reaped so we don't wait twice. */
    int reaped_flags[15] = {0};

    for (unsigned elapsed = checkpoint_interval; elapsed <= max_duration; elapsed += checkpoint_interval) {
        busy_sleep(checkpoint_interval);

        /* Blockingly reap any children whose assigned duration <= elapsed.
         * We wait for each expected child in the group so the following
         * `list_proc` reflects that they have been removed from /proc. */
        int reaped_count = 0;
        for (int j = 0; j < 15; ++j) {
            unsigned child_duration = durations[j / 3];
            if (reaped_flags[j]) continue;
            if (child_duration <= elapsed) {
                int st = 0;
                pid_t r = waitpid(pids[j], &st, 0);
                if (r > 0) {
                    reaped_flags[j] = 1;
                    reaped_count++;
                }
            }
        }
        if (reaped_count > 0) {
            printf("reaped %d children\n", reaped_count);
        }

        char label[64];
        snprintf(label, sizeof(label), "during children (t=%us)", elapsed);
        list_proc(label);
    }

    for (int i = 0; i < 15; ++i) {
        int status = 0;
        pid_t r = waitpid(pids[i], &status, 0);
        if (r > 0) {
            printf("reaped child pid=%d status=%d\n", (int)r, status);
        }
    }

    list_proc("after children");
    printf("start_fifteen_new_processes: done\n");
    return 0;
}
