#include <errno.h>
#include <fcntl.h>
#include <inttypes.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

#ifndef AT_EMPTY_PATH
#define AT_EMPTY_PATH 0x1000
#endif

struct kernel_stat {
    uint64_t st_dev;
    uint64_t st_ino;
    uint32_t st_mode;
    uint32_t st_nlink;
    uint32_t st_uid;
    uint32_t st_gid;
    uint64_t st_rdev;
    uint64_t __pad1;
    int64_t st_size;
    int64_t st_blksize;
    int64_t st_blocks;
    int64_t st_atime_sec;
    int64_t st_atime_nsec;
    int64_t st_mtime_sec;
    int64_t st_mtime_nsec;
    int64_t st_ctime_sec;
    int64_t st_ctime_nsec;
    int64_t st_birthtime_sec;
    int64_t st_birthtime_nsec;
};

static int rt_newfstatat(int dirfd, const char *path, struct kernel_stat *buf, int flags)
{
#ifdef SYS_newfstatat
    return syscall(SYS_newfstatat, dirfd, path, buf, flags);
#else
#error "SYS_newfstatat is not defined on this toolchain"
#endif
}

static const char *mode_to_kind(mode_t mode, off_t size)
{
    if (S_ISDIR(mode)) {
        return "directory";
    }
    if (S_ISREG(mode)) {
        return size == 0 ? "regular empty file" : "regular file";
    }
    if (S_ISCHR(mode)) {
        return "character device";
    }
    if (S_ISBLK(mode)) {
        return "block device";
    }
    if (S_ISFIFO(mode)) {
        return "fifo";
    }
    if (S_ISSOCK(mode)) {
        return "socket";
    }
    if (S_ISLNK(mode)) {
        return "symbolic link";
    }
    return "unknown";
}

static void mode_to_string(mode_t mode, char *out)
{
    const int masks[9] = {
        S_IRUSR, S_IWUSR, S_IXUSR, S_IRGRP, S_IWGRP, S_IXGRP, S_IROTH, S_IWOTH, S_IXOTH,
    };
    out[0] = S_ISDIR(mode) ? 'd' : '-';
    for (int i = 0; i < 9; ++i) {
        out[i + 1] = (mode & masks[i]) ? "rwx"[i % 3] : '-';
    }
    out[10] = '\0';
}

static void format_time(const struct timespec *ts, char *buf, size_t len)
{
    time_t sec = ts->tv_sec;
    struct tm tm_val;
    gmtime_r(&sec, &tm_val);
    strftime(buf, len, "%Y-%m-%d %H:%M:%S", &tm_val);
    size_t used = strlen(buf);
    snprintf(buf + used, len - used, ".%09ld +0000", ts->tv_nsec);
}

static const char *uid_to_name(uid_t uid)
{
    return uid == 0 ? "root" : "user";
}

static void dump_stat(const char *path, const struct kernel_stat *st)
{
    char perms[11];
    char time_buf[64];

    mode_to_string(st->st_mode, perms);

    printf("File: %s\n", path);
    printf("  Size: %-15ld Blocks: %-11ld IO Block: %-7ld %s\n",
           (long)st->st_size,
           (long)st->st_blocks,
           (long)st->st_blksize,
        mode_to_kind(st->st_mode, st->st_size));
    printf("Device: %lXh/%lud  Inode: %-12lu  Links: %lu\n",
           (unsigned long)st->st_dev,
           (unsigned long)st->st_dev,
           (unsigned long)st->st_ino,
           (unsigned long)st->st_nlink);
    printf("Access: (%04o/%-10s)  Uid: (%5u/%8s)   Gid: (%5u/%8s)\n",
           st->st_mode & 07777,
           perms,
           st->st_uid,
           uid_to_name(st->st_uid),
           st->st_gid,
           uid_to_name(st->st_gid));

    struct timespec ts;
    ts.tv_sec = st->st_atime_sec;
    ts.tv_nsec = st->st_atime_nsec;
    format_time(&ts, time_buf, sizeof(time_buf));
    printf("Access: %s\n", time_buf);
    ts.tv_sec = st->st_mtime_sec;
    ts.tv_nsec = st->st_mtime_nsec;
    format_time(&ts, time_buf, sizeof(time_buf));
    printf("Modify: %s\n", time_buf);
    ts.tv_sec = st->st_ctime_sec;
    ts.tv_nsec = st->st_ctime_nsec;
    format_time(&ts, time_buf, sizeof(time_buf));
    printf("Change: %s\n", time_buf);
    ts.tv_sec = st->st_birthtime_sec;
    ts.tv_nsec = st->st_birthtime_nsec;
    format_time(&ts, time_buf, sizeof(time_buf));
    printf(" Birth: %s\n", time_buf);
}

int main(int argc, char **argv)
{
    const char *target = argc > 1 ? argv[1] : "/proc/version";
    struct kernel_stat st = {0};
    int flags = target[0] == '\0' ? AT_EMPTY_PATH : 0;

    if (rt_newfstatat(AT_FDCWD, target, &st, flags) < 0) {
        printf("stat: failed on %s (errno=%d)\n", target, errno);
        return 1;
    }

    dump_stat(target[0] ? target : ".", &st);
    return 0;
}
