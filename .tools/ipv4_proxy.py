"""极简 IPv4 强制代理：cargo 在 IPv6 不可达环境下的救急方案。
监听 127.0.0.1:8899，把 CONNECT/普通 HTTP 请求转发到 IPv4 上游。
"""
import socket
import threading
from urllib.parse import urlparse

LISTEN = ("127.0.0.1", 8899)


def pipe(a, b):
    try:
        while True:
            data = a.recv(65536)
            if not data:
                break
            b.sendall(data)
    except Exception:
        pass
    finally:
        for s in (a, b):
            try:
                s.close()
            except Exception:
                pass


def connect_v4(host, port):
    infos = socket.getaddrinfo(host, port, socket.AF_INET, socket.SOCK_STREAM)
    af, st, proto, _, addr = infos[0]
    s = socket.socket(af, st, proto)
    s.settimeout(30)
    s.connect(addr)
    return s


def handle(conn):
    try:
        conn.settimeout(30)
        buf = b""
        while b"\r\n\r\n" not in buf:
            d = conn.recv(4096)
            if not d:
                return
            buf += d
        head = buf.split(b"\r\n\r\n", 1)[0].decode("latin1")
        lines = head.split("\r\n")
        method, target, ver = lines[0].split(" ")

        if method.upper() == "CONNECT":
            host, port = target.rsplit(":", 1)
            upstream = connect_v4(host, int(port))
            conn.sendall(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            threading.Thread(target=pipe, args=(conn, upstream), daemon=True).start()
            pipe(upstream, conn)
        else:
            u = urlparse(target)
            host, port = u.hostname, u.port or 80
            path = u.path or "/"
            if u.query:
                path += "?" + u.query
            upstream = connect_v4(host, port)
            req = f"{method} {path} {ver}\r\n" + "\r\n".join(lines[1:]) + "\r\n\r\n"
            upstream.sendall(req.encode("latin1"))
            threading.Thread(target=pipe, args=(conn, upstream), daemon=True).start()
            pipe(upstream, conn)
    except Exception:
        try:
            conn.close()
        except Exception:
            pass


def main():
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind(LISTEN)
    s.listen(128)
    print(f"ipv4-proxy listening on {LISTEN}", flush=True)
    while True:
        c, _ = s.accept()
        threading.Thread(target=handle, args=(c,), daemon=True).start()


if __name__ == "__main__":
    main()
