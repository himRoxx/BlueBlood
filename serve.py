#!/usr/bin/env python3
"""Small HTTP front end for Blueblood (standard library only).

GET /                  usage
GET /fetch?url=URL     rendered Markdown (needs Authorization: Bearer $BB_TOKEN)
"""
import hmac, json, os, threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit

from mcp_server import call_tool

TOKEN = os.environ.get("BB_TOKEN", "")
SLOTS = threading.BoundedSemaphore(2)  # each render can use a lot of memory


class Handler(BaseHTTPRequestHandler):
    def reply(self, status, text):
        body = text.encode()
        self.send_response(status)
        self.send_header("Content-Type", "text/plain; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        parts = urlsplit(self.path)
        if parts.path == "/":
            return self.reply(200, "Blueblood\nGET /fetch?url=https://... (token required)\n")
        if parts.path != "/fetch":
            return self.reply(404, "not found\n")
        given = self.headers.get("Authorization", "").encode()
        if not TOKEN or not hmac.compare_digest(given, f"Bearer {TOKEN}".encode()):
            return self.reply(401, "unauthorized\n")
        url = parse_qs(parts.query).get("url", [""])[0]
        if not SLOTS.acquire(blocking=False):
            return self.reply(429, "busy, try again\n")
        try:
            result = call_tool("fetch_page", {"url": url})
        finally:
            SLOTS.release()
        self.reply(502 if result["isError"] else 200, result["content"][0]["text"] + "\n")


if __name__ == "__main__":
    port = int(os.environ.get("PORT", "80"))
    ThreadingHTTPServer(("0.0.0.0", port), Handler).serve_forever()
