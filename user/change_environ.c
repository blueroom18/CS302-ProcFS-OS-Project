#include <fcntl.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

struct EnvList {
    char **entries;
    size_t count;
};

static void free_env_list(struct EnvList list) {
    if (!list.entries) {
        return;
    }
    for (size_t i = 0; i < list.count; ++i) {
        free(list.entries[i]);
    }
    free(list.entries);
}

static struct EnvList read_proc_environ(void) {
    struct EnvList result = {0};
    int fd = open("/proc/self/environ", O_RDONLY);
    if (fd < 0) {
        perror("open /proc/self/environ");
        return result;
    }

    char *entry_buf = malloc(256);
    if (!entry_buf) {
        perror("malloc");
        close(fd);
        return result;
    }
    size_t entry_cap = 256;
    size_t entry_len = 0;

    size_t entries_cap = 16;
    char **entries = calloc(entries_cap, sizeof(char *));
    if (!entries) {
        perror("calloc");
        free(entry_buf);
        close(fd);
        return result;
    }

    char chunk[512];
    bool read_error = false;

    while (!read_error) {
        ssize_t n = read(fd, chunk, sizeof(chunk));
        if (n < 0) {
            perror("read /proc/self/environ");
            read_error = true;
            break;
        }
        if (n == 0) {
            break;
        }
        for (ssize_t i = 0; i < n; ++i) {
            if (chunk[i] == '\0') {
                if (entry_len == 0) {
                    continue;
                }
                if (result.count == entries_cap) {
                    entries_cap *= 2;
                    char **tmp = realloc(entries, entries_cap * sizeof(char *));
                    if (!tmp) {
                        perror("realloc");
                        read_error = true;
                        break;
                    }
                    entries = tmp;
                }
                char *entry = malloc(entry_len + 1);
                if (!entry) {
                    perror("malloc");
                    read_error = true;
                    break;
                }
                memcpy(entry, entry_buf, entry_len);
                entry[entry_len] = '\0';
                entries[result.count++] = entry;
                entry_len = 0;
            } else {
                if (entry_len + 1 >= entry_cap) {
                    entry_cap *= 2;
                    char *tmp = realloc(entry_buf, entry_cap);
                    if (!tmp) {
                        perror("realloc");
                        read_error = true;
                        break;
                    }
                    entry_buf = tmp;
                }
                entry_buf[entry_len++] = chunk[i];
            }
        }
    }

    if (!read_error && entry_len > 0) {
        if (result.count == entries_cap) {
            entries_cap *= 2;
            char **tmp = realloc(entries, entries_cap * sizeof(char *));
            if (!tmp) {
                perror("realloc");
                read_error = true;
            } else {
                entries = tmp;
            }
        }
        if (!read_error) {
            char *entry = malloc(entry_len + 1);
            if (!entry) {
                perror("malloc");
                read_error = true;
            } else {
                memcpy(entry, entry_buf, entry_len);
                entry[entry_len] = '\0';
                entries[result.count++] = entry;
            }
        }
    }

    free(entry_buf);
    close(fd);

    if (read_error) {
        free_env_list((struct EnvList){entries, result.count});
        return (struct EnvList){0};
    }

    if (result.count == 0) {
        free(entries);
        return result;
    }

    result.entries = entries;
    return result;
}

static void print_env_label(const char *label, struct EnvList list) {
    printf("--- %s ---\n", label);
    for (size_t i = 0; i < list.count; ++i) {
        puts(list.entries[i]);
    }
}

static char **build_new_env(struct EnvList old, size_t *out_count) {
    struct Replacement {
        const char *prefix;
        const char *new_value;
    };

    struct Replacement replacements[] = {
        {"USER=", "USER=exec-user"},
        {"HOME=", "HOME=/home/user-exec"},
        {"PATH=", "PATH=/usr-exec/local/bin:/usr/bin:/bin"},
        {"SHELL=", "SHELL=/bin/sh_new"},
        {NULL, NULL}
    };

    const char *marker = "CHANGED_ENV_EXEC=1";

    char **new_env = calloc(old.count + 10, sizeof(char *));  // Extra space for additions
    if (!new_env) {
        perror("calloc");
        return NULL;
    }

    size_t idx = 0;
    bool replaced[4] = {false};  // Track if each replacement was used

    for (size_t i = 0; i < old.count; ++i) {
        bool was_replaced = false;
        for (size_t j = 0; replacements[j].prefix; ++j) {
            size_t prefix_len = strlen(replacements[j].prefix);
            if (strncmp(old.entries[i], replacements[j].prefix, prefix_len) == 0) {
                new_env[idx++] = strdup(replacements[j].new_value);
                replaced[j] = true;
                was_replaced = true;
                break;
            }
        }
        if (!was_replaced) {
            new_env[idx++] = strdup(old.entries[i]);
        }
    }

    // Add any replacements that weren't found in old
    for (size_t j = 0; replacements[j].prefix; ++j) {
        if (!replaced[j]) {
            new_env[idx++] = strdup(replacements[j].new_value);
        }
    }

    new_env[idx++] = strdup(marker);
    new_env[idx] = NULL;
    *out_count = idx;
    return new_env;
}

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

int main(int argc, char *argv[]) {
    setvbuf(stdout, NULL, _IONBF, 0);

    bool after_exec = getenv("CHANGED_ENV_EXEC") != NULL;

    if (after_exec) {
        // 输出当前新的环境变量 (After exec)
        struct EnvList current = read_proc_environ();
        if (current.entries) {
            print_env_label("After exec", current);
            free_env_list(current);
        }
        return 0;
    }

    // 输出原有的环境变量 (Before exec)
    struct EnvList before = read_proc_environ();
    print_env_label("Before exec", before);
    free_env_list(before);

    // 读取当前 env，构建新的 env (改变 USER 等)
    struct EnvList current = read_proc_environ();
    size_t new_count = 0;
    char **new_env = build_new_env(current, &new_count);
    free_env_list(current);

    if (!new_env) {
        fprintf(stderr, "failed to construct new environment\n");
        return 1;
    }

    // 通过 execve 改变环境变量
    execve(argv[0], argv, new_env);
    perror("execve");

    for (size_t i = 0; i < new_count; ++i) {
        free(new_env[i]);
    }
    free(new_env);
    return 1;
}

// 第一次运行（初始启动）：

// after_exec = getenv("CHANGED_ENV_EXEC") 返回 NULL（因为环境变量不存在），所以 after_exec = false。
// 跳过 if (after_exec) 块。
// 执行后面的代码：打印 --- Before exec ---（当前环境为空）。
// 构建新环境（添加 USER=exec-user 和 CHANGED_ENV_EXEC=1）。
// 调用 execve(argv[0], argv, new_env)，替换当前进程为新的自己，重新启动程序。
// 第二次运行（execve 后的新进程）。
// 现在环境变量 CHANGED_ENV_EXEC=1 存在，所以 after_exec = true。
// 进入 if (after_exec) 块，打印 --- After exec --- 和新的环境变量。
// 程序退出（return 0）。