import email.utils
import json
import ssl
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit

root = Path(sys.argv[1])
certificates = Path(sys.argv[2])
state_path = root / "requests.json"
ports_path = root / "ports.json"
stop_path = root / "stop"
state = {"requests": []}
lock = threading.Lock()
servers = {}
threads = {}


def save_state():
    temporary = state_path.with_suffix(".tmp")
    temporary.write_text(json.dumps(state, ensure_ascii=False, indent=2), encoding="utf-8")
    temporary.replace(state_path)


class Server(ThreadingHTTPServer):
    daemon_threads = True

    def handle_error(self, request, client_address):
        pass


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, format, *args):
        pass

    def reply(self, status, body=b'{"status":"ok"}\n', headers=None):
        if status not in (301, 302, 303, 307, 308, 429, 500, 502, 503, 504):
            body = body
        else:
            body = b""
        self.send_response(status)
        for name, value in (headers or {}).items():
            self.send_header(name, value)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.close_connection = True
        if body:
            self.wfile.write(body)

    def do_GET(self):
        path = urlsplit(self.path).path
        role = self.server.role
        port = self.server.server_port
        with lock:
            number = sum(1 for request in state["requests"] if request["role"] == role and request["path"] == path) + 1
            state["requests"].append({
                "role": role,
                "path": path,
                "number": number,
                "header_names": sorted(self.headers.keys(), key=str.lower),
                "credential_header_names": [name for name in ("Authorization", "Cookie", "X-Api-Key") if name in self.headers],
            })
            save_state()
        if path == "/ok":
            self.reply(200)
        elif path == "/html":
            self.reply(200, b"<html><body>not an offer</body></html>", headers={"Content-Type": "text/html"})
        elif path == "/access-denied":
            self.reply(403)
        elif path == "/retry/exhausted":
            self.reply(503, headers={"Retry-After": "0"})
        elif path == "/retry/cancel":
            self.reply(429, headers={"Retry-After": "5"})
        elif path == "/retry/seconds":
            self.reply(429 if number <= 2 else 200, headers={"Retry-After": "0"})
        elif path == "/retry/http-date":
            self.reply(429 if number == 1 else 200, headers={"Retry-After": email.utils.formatdate(time.time() + 1, usegmt=True)})
        elif path == "/retry/beyond-deadline":
            self.reply(429, headers={"Retry-After": "60"})
        elif path == "/retry/503":
            self.reply(503 if number <= 2 else 200, headers={"Retry-After": "0"})
        elif path == "/retry/500":
            self.reply(500, headers={"Retry-After": "0"})
        elif path == "/slow":
            time.sleep(6)
            try:
                self.reply(200)
            except (BrokenPipeError, ConnectionResetError):
                pass
        elif path.startswith("/redirect/ok/"):
            number = int(path.rsplit("/", 1)[1])
            self.reply(302 if number < 3 else 200, headers={"Location": f"/redirect/ok/{number + 1}"})
        elif path.startswith("/redirect/many/"):
            number = int(path.rsplit("/", 1)[1])
            self.reply(302, headers={"Location": f"/redirect/many/{number + 1}"})
        elif path == "/redirect/cross":
            self.reply(302, headers={"Location": f"https://127.0.0.1:{port}/ok"})
        elif path == "/redirect/downgrade":
            self.reply(302, headers={"Location": f"http://localhost:{port}/ok"})
        elif path == "/large":
            size = 16 * 1024 * 1024 + 1
            self.send_response(200)
            self.send_header("Content-Length", str(size))
            self.send_header("Connection", "close")
            self.end_headers()
            self.close_connection = True
            try:
                chunk = b"x" * 65536
                for _ in range(size // len(chunk)):
                    self.wfile.write(chunk)
                self.wfile.write(b"x" * (size % len(chunk)))
            except (BrokenPipeError, ConnectionResetError):
                pass
        else:
            self.reply(404)

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        if length > 65536:
            self.reply(413, b"")
            return
        self.rfile.read(length)
        self.do_GET()


for role in ("valid", "expired", "wrong_host", "self_signed"):
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.minimum_version = ssl.TLSVersion.TLSv1_2
    context.load_cert_chain(certificates / f"{role}.pem", certificates / f"{role}.key")
    server = Server(("127.0.0.1", 0), Handler)
    server.role = role
    server.socket = context.wrap_socket(server.socket, server_side=True)
    servers[role] = server
    threads[role] = threading.Thread(target=server.serve_forever, name=f"https-{role}", daemon=True)
    threads[role].start()

ports_path.write_text(json.dumps({role: server.server_port for role, server in servers.items()}), encoding="utf-8")
try:
    while not stop_path.exists():
        time.sleep(0.05)
finally:
    for server in servers.values():
        server.shutdown()
        server.server_close()
    for thread in threads.values():
        thread.join(timeout=5)
    save_state()
