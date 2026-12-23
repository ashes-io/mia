# Runs a command on a new pseudo-terminal and relays it over stdin and stdout.
# File descriptor 3 gets "pid <n>", then "exit <code>" or "signal <n>". Closing
# stdin hangs the terminal up, like closing a terminal window.
# Usage: python3 pty-bridge.py <cols> <rows> <command> [args...]
import fcntl, os, pty, select, struct, sys, termios

cols, rows, argv = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3:]
pid, master = pty.fork()
if pid == 0:
    os.close(3)
    fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
    os.execvp(argv[0], argv)
os.write(3, b"pid %d\n" % pid)
inputs = [0, master]
while master in inputs:
    ready, _, _ = select.select(inputs, [], [])
    if 0 in ready:
        data = os.read(0, 65536)
        if data:
            while data:
                data = data[os.write(master, data):]
        else:
            break
    if master in ready:
        try:
            data = os.read(master, 65536)
        except OSError:
            data = b""
        if not data:
            break
        while data:
            data = data[os.write(1, data):]
os.close(master)
_, status = os.waitpid(pid, 0)
if os.WIFSIGNALED(status):
    os.write(3, b"signal %d\n" % os.WTERMSIG(status))
else:
    os.write(3, b"exit %d\n" % os.WEXITSTATUS(status))
