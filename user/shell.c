#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <stdio.h>

#define NUM 1024
#define MAX_ARGS 32

int execute(char *command)
{
    while (*command == ' ' || *command == '\t')
    {
        command++;
    }

    if (*command == '\0')
    {
        return 0;
    }

    char *argv[MAX_ARGS];
    int argc = 0;
    char *saveptr = NULL;
    char *token = strtok_r(command, " \t", &saveptr);
    if (!token)
    {
        return 0;
    }

    while (token && argc < MAX_ARGS - 1)
    {
        argv[argc++] = token;
        token = strtok_r(NULL, " \t", &saveptr);
    }
    argv[argc] = NULL;

    if (strcmp(argv[0], "exit") == 0)
    {
        exit(0);
    }

    pid_t pid = fork();
    if (pid < 0)
    {
        perror("Fork failed");
        return -1;
    }
    else if (pid == 0)
    {
        char *envp[] = {
            "PATH=/usr/local/bin:/usr/bin:/bin",
            "USER=user",
            "HOME=/home/user",
            "SHELL=/bin/sh",
            "TERM=xterm",
            NULL
        };
        execve(argv[0], argv, envp);
        fprintf(stderr, "Unknown command: %s\n", argv[0]);
        exit(EXIT_FAILURE);
    }
    else
    {
        int status;
        waitpid(pid, &status, 0);
    }
    return 0;
}

int main()
{
    // Disable buffer in STDOUT
    setvbuf(stdout, NULL, _IONBF, 0);
    printf("Running Shell...\n");
    while (1)
    {
        char command[NUM];
        printf("~ # ");
        char *cmd = fgets(command, NUM, stdin);
        command[strlen(cmd) - 1] = '\0';
        printf("\n Running command: %s\n", command);
        execute(command);
    }
}