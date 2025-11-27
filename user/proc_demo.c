#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static void dump_file(const char *path)
{
    char buffer[256];
    int fd = open(path, O_RDONLY);
    if (fd < 0)
    {
        perror(path);
        return;
    }

    printf("== %s ==\n", path);
    int len = read(fd, buffer, sizeof(buffer) - 1);
    if (len < 0)
    {
        perror("read");
        close(fd);
        return;
    }
    buffer[len] = '\0';
    printf("%s\n", buffer);
    close(fd);
}

int main(void)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    dump_file("/proc/version");
    dump_file("/proc/meminfo");
    return 0;
}
