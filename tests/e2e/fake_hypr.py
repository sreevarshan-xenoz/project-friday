"""A fake Hyprland event socket (`.socket2.sock`) for tests/e2e/launch-seen.sh.

usage: fake_hypr.py <socket path> <control fifo> <log file>

Every line written to the control fifo is sent to every connected client, so the test decides
when an event happens (a barrier, never a timer). The log gets one word per thing that happened:
`accept` when a client connects and `closed` when one goes away. Nothing here is a real session.
"""

import os
import selectors
import socket
import sys

sock_path, fifo_path, log_path = sys.argv[1:4]


def log(word: str) -> None:
    with open(log_path, "a") as f:
        f.write(word + "\n")


srv = socket.socket(socket.AF_UNIX)
srv.bind(sock_path)
srv.listen(8)
# Read-write, so the fifo never reports end of file when a writer leaves.
fifo = os.open(fifo_path, os.O_RDWR)
sel = selectors.DefaultSelector()
sel.register(srv, selectors.EVENT_READ, "listen")
sel.register(fifo, selectors.EVENT_READ, "fifo")
clients: list[socket.socket] = []
pending = b""
log("ready")
while True:
    for key, _ in sel.select():
        if key.data == "listen":
            conn, _addr = srv.accept()
            conn.setblocking(False)
            clients.append(conn)
            sel.register(conn, selectors.EVENT_READ, "client")
            log("accept")
        elif key.data == "fifo":
            pending += os.read(fifo, 4096)
            while b"\n" in pending:
                line, pending = pending.split(b"\n", 1)
                for c in list(clients):
                    try:
                        c.sendall(line + b"\n")
                    except OSError:
                        pass
        else:
            client = key.fileobj
            assert isinstance(client, socket.socket)
            try:
                data = client.recv(4096)
            except OSError:
                data = b""
            if not data:
                sel.unregister(client)
                clients.remove(client)
                client.close()
                log("closed")
