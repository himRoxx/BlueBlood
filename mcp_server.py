#!/usr/bin/env python3
"""Blueblood MCP server (stdio, newline-delimited JSON-RPC, standard library only).

A thin wrapper around r2, get.sh, health and md.
Set BB_ALLOW_PRIVATE=1 to allow localhost and private-network URLs.
"""
import ipaddress, json, os, re, signal, socket, subprocess, sys
from urllib.parse import urlsplit

HOME = os.environ.get("BB_HOME") or os.path.dirname(os.path.abspath(__file__))
VERSIONS = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"]
MAX_CHARS = 40000
# Keep in step with blocked() in get.sh.
BOT_CHECK = re.compile(r"enable javascript|verify (that )?you are (a )?human|just a moment|verifying your browser",
                       re.IGNORECASE)


class ToolError(Exception):
    pass


def check_url(url):
    if not isinstance(url, str) or not url.startswith(("http://", "https://")):
        raise ToolError("url must start with http:// or https://")
    if any(c <= " " for c in url):
        raise ToolError("url must not contain spaces or control characters")
    host = urlsplit(url).hostname
    if not host:
        raise ToolError("url has no host")
    if os.environ.get("BB_ALLOW_PRIVATE") == "1":
        return url
    # Checks the requested host only, not redirects or requests made by page scripts.
    try:
        addresses = {info[4][0] for info in socket.getaddrinfo(host, None)}
    except (OSError, UnicodeError):
        raise ToolError(f"cannot resolve {host}")
    if not all(ipaddress.ip_address(a.split("%")[0]).is_global for a in addresses):
        raise ToolError(f"{host} is a local or private address (set BB_ALLOW_PRIVATE=1 to allow)")
    return url


def integer(args, key, default, low, high):
    value = args.get(key, default)
    if not isinstance(value, int) or isinstance(value, bool) or not low <= value <= high:
        raise ToolError(f"{key} must be an integer from {low} to {high}")
    return value


def run(argv, timeout, stdin=b"", env=None):
    """Run a Blueblood tool. The child never sees the server's own stdin."""
    try:
        proc = subprocess.Popen(argv, cwd=HOME, env={**os.environ, **(env or {})},
                                stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                stderr=subprocess.PIPE, start_new_session=True)
    except OSError as err:
        raise ToolError(f"cannot run {argv[0]}: {err}")
    try:
        out, err = proc.communicate(stdin, timeout=timeout)
    except subprocess.TimeoutExpired:
        os.killpg(proc.pid, signal.SIGKILL)  # also stops the children of shell scripts
        proc.communicate()
        raise ToolError(f"timed out after {timeout} seconds")
    return proc.returncode, out.decode("utf-8", "replace"), err.decode("utf-8", "replace").strip()


def tool_path(name):
    return os.path.join(HOME, name)


def fetch_page(args):
    url = check_url(args.get("url"))
    fmt = args.get("format", "markdown")
    if fmt not in ("markdown", "html"):
        raise ToolError("format must be 'markdown' or 'html'")
    flags = ["--html"] if fmt == "html" else []
    # Longer than the render timeout in r2, so that r2 reports its own failure.
    limit = int(os.environ.get("BB_TIMEOUT") or 180) + 20
    code, out, err = run(["sh", tool_path("r2"), *flags, url], limit)
    if code != 0 or not out.strip():
        raise ToolError(err or f"could not render {url}")
    markdown = run([tool_path("md")], 30, stdin=out.encode())[1] if fmt == "html" else out
    if len(markdown.encode()) < 3000 and BOT_CHECK.search(markdown):
        raise ToolError(f"{url} returned a bot check, not the page")
    return out


def crawl_site(args):
    url = check_url(args.get("url"))
    depth = integer(args, "depth", 1, 0, 3)
    pages = integer(args, "max_pages", 10, 1, 50)
    code, out, err = run(["sh", tool_path("get.sh"), "--show", "--depth", str(depth), url],
                         600, env={"MAX_PAGES": str(pages)})
    if not out.strip():
        raise ToolError(err or f"could not crawl {url}")
    return out + (f"\n\nSome pages failed:\n{err}" if code != 0 else "")


def health_check(args):
    urls = args.get("urls")
    if not isinstance(urls, list) or not 1 <= len(urls) <= 20:
        raise ToolError("urls must be a list of 1 to 20 URLs")
    urls = [check_url(u) for u in urls]
    # Exit status 1 means a URL is down, which is a result rather than an error.
    code, out, err = run([tool_path("health"), *urls], 10 * len(urls))
    if code not in (0, 1) or not out.strip():
        raise ToolError(err or f"health failed with exit status {code}")
    return out


def html_to_markdown(args):
    html = args.get("html")
    if not isinstance(html, str) or not html:
        raise ToolError("html must be a non-empty string")
    data = html.encode()
    if len(data) >= 8388607:
        raise ToolError("html must be smaller than 8 MB")
    code, out, err = run([tool_path("md")], 30, stdin=data)
    if code != 0:
        raise ToolError(err or f"md failed with exit status {code}")
    return out


URL = {"type": "string", "description": "Absolute http(s) URL"}
LIMIT = {"type": "integer", "minimum": 1000, "maximum": 500000, "default": MAX_CHARS,
         "description": "Truncate the result after this many characters"}

TOOLS = {
    "fetch_page": (fetch_page,
        "Render one web page with JavaScript and return it as Markdown or HTML.",
        {"url": URL, "format": {"type": "string", "enum": ["markdown", "html"], "default": "markdown"}},
        ["url"]),
    "crawl_site": (crawl_site,
        "Render a page and follow links on the same host, returning Markdown. "
        "Fails if the first page has very little text (see MIN); use fetch_page for short pages.",
        {"url": URL,
         "depth": {"type": "integer", "minimum": 0, "maximum": 3, "default": 1},
         "max_pages": {"type": "integer", "minimum": 1, "maximum": 50, "default": 10}},
        ["url"]),
    "health_check": (health_check,
        "Report the HTTP status and UP/DOWN for each URL.",
        {"urls": {"type": "array", "items": URL, "minItems": 1, "maxItems": 20}},
        ["urls"]),
    "html_to_markdown": (html_to_markdown,
        "Convert an HTML string to Markdown. No network access.",
        {"html": {"type": "string"}},
        ["html"]),
}


def list_tools():
    return [{"name": name, "description": text,
             "inputSchema": {"type": "object", "properties": {**props, "max_chars": LIMIT},
                             "required": required}}
            for name, (_, text, props, required) in TOOLS.items()]


def call_tool(name, args):
    try:
        limit = integer(args, "max_chars", MAX_CHARS, 1000, 500000)
        text = TOOLS[name][0](args)
        if len(text) > limit:
            text = text[:limit] + f"\n\n[truncated: {len(text) - limit} more characters]"
        failed = False
    except ToolError as err:
        text, failed = str(err), True
    return {"content": [{"type": "text", "text": text}], "isError": failed}


def handle(message):
    """Return the response for one message, or None for notifications."""
    if not isinstance(message, dict):
        return {"jsonrpc": "2.0", "id": None, "error": {"code": -32600, "message": "invalid request"}}
    if "id" not in message or "method" not in message:
        return None
    reply = {"jsonrpc": "2.0", "id": message["id"]}
    method, params = message["method"], message.get("params") or {}
    if method == "initialize":
        asked = params.get("protocolVersion")
        reply["result"] = {"protocolVersion": asked if asked in VERSIONS else VERSIONS[0],
                           "capabilities": {"tools": {}},
                           "serverInfo": {"name": "blueblood", "version": "0.1.0"}}
    elif method == "ping":
        reply["result"] = {}
    elif method == "tools/list":
        reply["result"] = {"tools": list_tools()}
    elif method == "tools/call":
        name, args = params.get("name"), params.get("arguments") or {}
        if name not in TOOLS or not isinstance(args, dict):
            reply["error"] = {"code": -32602, "message": f"unknown tool or bad arguments: {name}"}
        else:
            reply["result"] = call_tool(name, args)
    else:
        reply["error"] = {"code": -32601, "message": f"method not found: {method}"}
    return reply


def main():
    for line in sys.stdin.buffer:
        if not line.strip():
            continue
        try:
            reply = handle(json.loads(line))
        except ValueError:
            reply = {"jsonrpc": "2.0", "id": None, "error": {"code": -32700, "message": "parse error"}}
        except Exception as err:  # keep serving after an unexpected failure
            print(f"blueblood-mcp: {err!r}", file=sys.stderr)
            reply = {"jsonrpc": "2.0", "id": None, "error": {"code": -32603, "message": "internal error"}}
        if reply is not None:
            print(json.dumps(reply), flush=True)


if __name__ == "__main__":
    main()
