"""Listens on one port, over TCP and UDP, and writes down everything that
reaches it. Used by lab-check.sh: a page that runs in Threshold's window
should reach nothing here."""
import socket, sys, threading, time

port = int(sys.argv[1])
log = open(sys.argv[2], "a", buffering=1)

def tcp():
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind(("127.0.0.1", port))
    s.listen(64)
    while True:
        c, _ = s.accept()
        c.settimeout(1)
        try:
            first = c.recv(200).split(b"\r\n")[0].decode("latin-1")
        except Exception:
            first = "(nothing sent)"
        log.write(f"{time.strftime('%H:%M:%S')} TCP {first}\n")
        try:
            c.sendall(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nAccess-Control-Allow-Origin: *\r\n\r\nok")
        except Exception:
            pass
        c.close()

def udp():
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.bind(("127.0.0.1", port))
    while True:
        data, _ = s.recvfrom(2048)
        log.write(f"{time.strftime('%H:%M:%S')} UDP {len(data)} bytes (a STUN request is WebRTC)\n")

threading.Thread(target=udp, daemon=True).start()
tcp()
