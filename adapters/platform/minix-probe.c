/* Optional native MINIX 3 target. Use libc so MINIX owns the message ABI. */
#include <sys/types.h>
#include <sys/utsname.h>
#include <sys/wait.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

int main(int argc, char **argv) {
    struct utsname os;
    int request[2], response[2], status;
    pid_t parent, child, value;
    ssize_t sent, received;
    (void)argv;

    if (argc != 1 || uname(&os) < 0 ||
        (strcmp(os.sysname, "Minix") && strcmp(os.sysname, "MINIX")) ||
        strncmp(os.release, "3.", 2))
        return 64;

    parent = getpid();
    if (parent <= 0 || pipe(request) || pipe(response))
        return 1;
    child = fork();
    if (child < 0)
        return 1;
    if (child == 0) {
        close(request[1]);
        close(response[0]);
        received = read(request[0], &value, sizeof(value));
        close(request[0]);
        if (received != sizeof(value) || value != getppid() || value != parent)
            _exit(1);
        value = getpid();
        sent = write(response[1], &value, sizeof(value));
        close(response[1]);
        _exit(sent == sizeof(value) ? 0 : 1);
    }
    close(request[0]);
    close(response[1]);
    sent = write(request[1], &parent, sizeof(parent));
    close(request[1]);
    received = read(response[0], &value, sizeof(value));
    close(response[0]);
    if (waitpid(child, &status, 0) != child || !WIFEXITED(status) ||
        WEXITSTATUS(status) != 0 || sent != sizeof(parent) ||
        received != sizeof(value) || value != child)
        return 1;
    if (puts("MINIX3 runtime=ok pipe=ok") < 0 || fflush(stdout))
        return 1;
    return 0;
}
