#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
#include <string.h>
/**
* 申请大量内存以观察内存使用情况
*/
#define STEP (1024 * 1024) // 1 MiB
#define COUNT 16           // 总共申请 16 MiB

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    for (int i = 0; i < COUNT; i++) {
        void *buf = malloc(STEP);
        if (!buf) {
            perror("malloc");
            break;
        }
        printf("allocated %d MiB\n", (i + 1));
        // 触碰一下，确保真的分配了物理页
        memset(buf, 0xA5, STEP);
        sleep(1);
    }
    printf("press enter to exit\n");
    getchar();
    return 0;
}