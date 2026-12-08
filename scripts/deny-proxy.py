#!/usr/bin/env python3
"""A tiny HTTP proxy that records and refuses all outbound requests."""

import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class DenyProxy(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def _deny(self):
        target = self.path
        if self.command == "CONNECT":
            host_port = target.rsplit("@", 1)[-1]
        else:
            from urllib.parse import urlsplit
            parts = urlsplit(target)
            host_port = parts.netloc.rsplit("@", 1)[-1] or self.headers.get("Host", "unknown")
            try:
                if parts.hostname:
                    port = parts.port or (80 if parts.scheme == "http" else 443)
                    host_port = f"{parts.hostname}:{port}"
            except ValueError:
                host_port = "invalid-host"
        with open(self.server.log_path, "a", encoding="utf-8") as log:
            log.write(host_port + "\n")
        body = b"Outbound network access is denied by the test proxy.\n"
        self.send_response(403, "Forbidden")
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)

    do_GET = do_POST = do_PUT = do_PATCH = do_DELETE = do_OPTIONS = do_HEAD = _deny
    do_CONNECT = _deny

    def log_message(self, _format, *_args):
        pass


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--log", required=True)
    parser.add_argument("--port-file", required=True)
    args = parser.parse_args()
    server = ThreadingHTTPServer(("127.0.0.1", 0), DenyProxy)
    server.log_path = args.log
    with open(args.port_file, "w", encoding="ascii") as port_file:
        port_file.write(str(server.server_address[1]))
    server.serve_forever()


if __name__ == "__main__":
    main()
