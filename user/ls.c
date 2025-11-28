#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>

struct linux_dirent64 {
    uint64_t       d_ino;   // inode number
    int64_t        d_off;   // offset to next dirent(from kernel PoV)
    unsigned short d_reclen;// size of this record, including name+padding
    unsigned char  d_type;  // type of file
    char           d_name[];// null-terminated filename
};

static void list_dir(const char *path)
{
    char buf[512];
    int fd = open(path, O_RDONLY | O_DIRECTORY);
    if (fd < 0) {
        perror(path);
        return;
    }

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
            break; // EOF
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
}

int main(int argc, char **argv)
{
    setvbuf(stdout, NULL, _IONBF, 0); // avoid stdio buffering surprises
    const char *target = (argc > 1) ? argv[1] : "/proc";
    list_dir(target);
    return 0;
}