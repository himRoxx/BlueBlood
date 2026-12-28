# Blueblood

[![Docker](https://github.com/himRoxx/BlueBlood/actions/workflows/docker.yml/badge.svg)](https://github.com/himRoxx/BlueBlood/actions/workflows/docker.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**Turn JavaScript-heavy web pages into Markdown for AI agents, without running Chrome.**

Fetch [a page that builds its content with JavaScript](https://quotes.toscrape.com/js/) and convert the HTML directly, and you get only the page header:

```
#  [Quotes to Scrape](/)

[Login](/login)
```

Blueblood runs the page's scripts first, so the content is there:

```
#  [Quotes to Scrape](/)

[Login](/login)

“The world as we have created it is a process of our thinking. It cannot be changed without changing our thinking.”by Albert Einstein

Tags: change deep-thoughts thinking world
...
```

It is a small Rust renderer (QuickJS, no browser engine), an MCP server, and command-line tools written in Blueblood's own self-hosting language.

- **Render** JavaScript-driven pages to HTML or Markdown, without a full browser
- **Crawl** same-host links to a chosen depth
- **Check** whether URLs are up
- **Serve** all of this to AI agents over the Model Context Protocol (MCP)
- **Compile** `.bb` programs to static x86-64 Linux binaries with a compiler written in Blueblood itself

## Contents

- [Quick start](#quick-start)
- [How it works](#how-it-works)
- [Building from source](#building-from-source)
- [Command-line usage](#command-line-usage)
- [MCP server](#mcp-server)
- [Proxies](#proxies)
- [Configuration](#configuration)
- [The Blueblood language](#the-blueblood-language)
- [Limitations](#limitations)
- [Project layout](#project-layout)
- [Responsible use](#responsible-use)

## Quick start

Try the prebuilt image (x86-64), with nothing to compile:

```sh
docker run --rm ghcr.io/himroxx/blueblood --show https://quotes.toscrape.com/js/
```

To use it as an MCP server, add this to your client configuration:

```json
{
  "mcpServers": {
    "blueblood": {
      "command": "docker",
      "args": ["run", "--rm", "-i", "ghcr.io/himroxx/blueblood", "mcp"]
    }
  }
}
```

Or build it yourself:

```sh
docker build -t blueblood .

# Render a page to Markdown
docker run --rm blueblood --show https://quotes.toscrape.com/js/

# Follow same-host links one level deep
docker run --rm blueblood --show --depth 1 https://quotes.toscrape.com/js/

# Check URL status
docker run --rm blueblood health https://example.com
```

Or with Docker Compose:

```sh
docker compose build
docker compose run --rm blueblood --show https://quotes.toscrape.com/js/
```

The first build compiles BoringSSL from source, so it takes a while.

> The crawler rejects a first page with less than 1000 bytes of Markdown, to catch failed or blocked renders. For genuinely short pages such as `example.com`, set `-e MIN=1`.

## How it works

```mermaid
flowchart LR
    agent[AI agent] -->|MCP over stdio| mcp[mcp_server.py]
    user[Shell] --> get[get.sh<br/>crawler]
    mcp --> get
    mcp --> r2[r2<br/>render one page]
    mcp --> health[health]
    mcp --> md[md<br/>HTML to Markdown]
    get --> r2
    r2 --> proxy[proxy.sh<br/>rotation]
    r2 --> render[render<br/>Rust + QuickJS]
    r2 --> md
```

| Component | Written in | Role |
|---|---|---|
| `render` | Rust | Fetches a URL, runs its JavaScript in QuickJS against a lightweight DOM, and dumps the result |
| `r2` | POSIX shell | Renders one page and converts it to Markdown |
| `get.sh` | POSIX shell | Crawls same-host links, rotating proxies on failure |
| `md` | Blueblood | Converts HTML to Markdown |
| `health` | Blueblood | Reports HTTP status and UP/DOWN |
| `bbc` | Blueblood | The self-hosted compiler |
| `bbc.py` | Python | The bootstrap compiler used to build `bbc` |
| `mcp_server.py` | Python (stdlib only) | MCP server wrapping the tools |

## Building from source

### Requirements

- x86-64 Linux
- Python 3
- GNU binutils (`as`, `ld`)
- `curl` at `/usr/bin/curl` (used by `md` and `health`)
- A Rust toolchain, CMake and libclang (for the renderer)

### Build

```sh
# 1. Bootstrap the compiler with Python
python3 bbc.py bbc.bb

# 2. Build the tools with the self-hosted compiler
./build.sh hello
./build.sh md
./build.sh health

# 3. Build the renderer
cargo build --release --manifest-path renderer/Cargo.toml
cp renderer/target/release/render .
```

`./hello` should print `49`.

## Command-line usage

### Render a single page: `r2`

```sh
./r2 https://example.com          # Markdown
./r2 --html https://example.com   # rendered HTML
```

### Crawl a site: `get.sh`

```sh
./get.sh --show [--depth N] URL
```

| Option | Meaning |
|---|---|
| `--show`, `-s` | Print the Markdown. Without it, only a per-page summary goes to stderr |
| `--depth N` | Follow same-host links up to `N` levels (default `0`) |

With `--depth` above 0, each page is preceded by a `# <url>` heading. The crawl stops after `MAX_PAGES` pages (default 50).

### Convert HTML to Markdown: `md`

```sh
./md https://example.com    # fetches with curl, no JavaScript
./md < page.html            # reads HTML from stdin
```

`md` drops scripts, styles, SVGs, navigation, headers, footers, sidebars, forms and buttons. When a page has a single `<article>`, or a `<main>`, only that part is converted.

### Check URLs: `health`

```sh
./health https://example.com https://example.org
```

Each URL is printed with its status code and `UP` (200–399) or `DOWN`. A status of `0` means no response.

| Exit status | Meaning |
|---|---|
| `0` | All URLs are up |
| `1` | At least one URL is down |
| `2` | No URL given |

### Use the renderer directly: `render`

```sh
./render [--proxy URL] [--quiet] fetch URL \
    [--dump html|text] \
    [--wait-until domcontentloaded|load|networkidle0] \
    [--timeout 30] \
    [--fingerprint random|NAME] [--lang en-US] [--timezone Area/City]

./render fingerprints    # list browser identities
```

Each render uses one browser identity (Chrome, Edge, Firefox or Safari) for both the network layer and what page scripts can see. `--fingerprint` accepts `random`, a preset such as `chrome-linux`, a browser such as `firefox`, or an OS such as `windows`.

## MCP server

`mcp_server.py` speaks newline-delimited JSON-RPC over stdio.

### Client configuration

With Docker:

```json
{
  "mcpServers": {
    "blueblood": {
      "command": "docker",
      "args": ["run", "--rm", "-i", "blueblood", "mcp"]
    }
  }
}
```

From a local build:

```json
{
  "mcpServers": {
    "blueblood": {
      "command": "python3",
      "args": ["/absolute/path/to/blueblood/mcp_server.py"]
    }
  }
}
```

### Tools

| Tool | Arguments | Description |
|---|---|---|
| `fetch_page` | `url`, `format` (`markdown` or `html`) | Renders one page |
| `crawl_site` | `url`, `depth` (0–3, default 1), `max_pages` (1–50, default 10) | Crawls same-host links |
| `health_check` | `urls` (1–20) | Reports status for each URL |
| `html_to_markdown` | `html` | Converts a string, with no network access |

Every tool also accepts `max_chars` (1,000–500,000, default 40,000) to limit the result size.

### Private network access

By default the server rejects URLs that resolve to localhost or private addresses. Set `BB_ALLOW_PRIVATE=1` to allow them.

> **Warning:** this check covers only the requested host, not redirects or requests made by page scripts. Do not treat it as a complete SSRF defence. If the server handles untrusted input, restrict its network access as well.

## Proxies

`r2` and `get.sh` can route through proxies and rotate between them. `md` and `health` do not use this rotation.

The first configured source wins:

1. `PROXY`: a single proxy URL
2. `PROXIES`: a comma- or newline-separated list
3. `PROXY_FILE`: a file with one proxy per line (default `proxies.txt`)

Supported forms are `http://`, `https://`, `socks4://`, `socks5://` and `socks5h://` URLs, with optional `user:pass@`. A bare `host:port` is treated as HTTP.

```sh
PROXY=http://user:pass@proxy.example:8000 ./r2 https://example.com
./proxy.sh list     # also: next, count
```

`BB_PROXY` overrides rotation for `r2`.

> **Warning:** never commit real proxy credentials. The `Dockerfile` also copies `proxies.txt` into the image, so remove credentials from it before building an image you plan to share. Pass them at run time instead, for example with `-e PROXY=...`.

## Configuration

| Variable | Default | Used by | Purpose |
|---|---|---|---|
| `PROXY` | unset | `proxy.sh` | Single proxy |
| `PROXIES` | unset | `proxy.sh` | Proxy list |
| `PROXY_FILE` | `./proxies.txt` | `proxy.sh` | Proxy list file |
| `PROXY_STATE` | `./.proxy_index` | `proxy.sh` | Rotation position (`/tmp/.proxy_index` in Docker) |
| `PROXY_RETRIES` | number of proxies | `get.sh` | Attempts per page, capped at the number of proxies |
| `BB_PROXY` | unset | `r2` | Force a specific proxy |
| `BB_TIMEOUT` | `180` | `r2`, `mcp_server.py` | Seconds allowed to render one page |
| `MIN` | `1000` | `get.sh` | Minimum Markdown size in bytes for the first page |
| `MAX_PAGES` | `50` | `get.sh` | Page limit per crawl |
| `BB_FINGERPRINT` | `random` | `render` | Browser identity |
| `BB_LANG` | `en-US` | `render` | Browser language |
| `BB_TZ` | random US zone | `render` | Time zone |
| `BB_HOME` | script directory | `mcp_server.py` | Location of the tools |
| `BB_ALLOW_PRIVATE` | unset | `mcp_server.py` | Allow private and local URLs |

## The Blueblood language

A small compiled language that targets x86-64 Linux and uses no libc.

```rust
fn square(x: int) -> int {
    return x * x
}

fn main() {
    print(square(7))
}
```

Compile and run:

```sh
./build.sh hello && ./hello
```

This runs the following:

```sh
./bbc < hello.bb > hello.s
as hello.s runtime.s -o hello.o
ld hello.o -o hello
```

### Features

- **Types:** `int` and `str`. Annotations are required on parameters but are not type-checked
- **Statements:** `let`, assignment, `if` / `else`, `while`, `return`
- **Operators:** `+ - * / %` and `== != < > <= >=`, plus unary `-`
- **Literals:** integers, `'c'` characters and `"strings"` (strings have no escape sequences)
- **Comments:** `//`
- **Functions:** up to 6 parameters; a parameterless `fn main()` is required
- **Not supported:** `&&`, `||`, `!`, `else if` (nest an `if` inside `else`), `break`, `continue`

### Built-in functions

| Function | Description |
|---|---|
| `print(n)` | Print an integer and a newline |
| `puts(s)` | Print a string and a newline |
| `putc(c)` / `eputc(c)` | Write a byte to stdout / stderr |
| `argc()` / `arg(i)` | Command-line arguments, not counting the program name |
| `len(s)` / `at(s, i)` | String length / byte at index |
| `read_input()` | All of stdin (up to 8 MB) |
| `alloc(n)` | `n` zeroed 8-byte cells from a 32 MB arena |
| `load(p, i)` / `store(p, i, v)` | Read or write cell `i` |
| `fetch(url)` | Download with `curl`; returns `""` on failure (up to 8 MB) |
| `check(url)` | HTTP status code, or `0` for no response |
| `exit(n)` | Exit with status `n` |

`at`, `load` and `store` do no bounds checking. `fetch` and `read_input` each reuse one buffer, so a new call overwrites the previous result.

## Limitations

The renderer is deliberately lightweight and is not a full browser.

- No layout or painting: element sizes and positions are zero
- `MutationObserver` and `IntersectionObserver` are stubs, so content that depends on them may not appear
- `Intl` is only minimally implemented
- Common analytics, advertising and reCAPTCHA scripts are skipped
- Timers longer than 5 seconds are ignored

| Resource | Limit |
|---|---|
| HTTP response | 16 MB |
| Scripts per page | 128 |
| Size per script | 1.5 MB |
| Pending timers | 64 |
| JavaScript memory | 96 MB |
| Process virtual memory (via `r2`) | about 1 GB |

`md` is a simple converter: tables are flattened, images are dropped and relative links stay relative.

## Project layout

```
.
├── renderer/             # Rust renderer (render)
│   └── src/
├── bbc.py                # bootstrap compiler
├── bbc.bb                # self-hosted compiler
├── runtime.s             # assembly runtime
├── build.sh              # compile a .bb program
├── md.bb                 # HTML to Markdown
├── health.bb             # URL checker
├── hello.bb              # example program
├── r2                    # render one page
├── get.sh                # crawler
├── proxy.sh              # proxy rotation
├── proxies.txt           # proxy list
├── mcp_server.py         # MCP server
├── Dockerfile
├── docker-compose.yml
└── docker-entrypoint.sh
```

## Feedback and contributing

If a page renders wrong, [open an issue](https://github.com/himRoxx/BlueBlood/issues/new/choose) with the URL. See [CONTRIBUTING.md](CONTRIBUTING.md) to work on the code.

## Responsible use

Blueblood can present itself as a mainstream browser and rotate proxies. Only use it where you are allowed to: follow each site's terms of service and `robots.txt` (Blueblood does not read it for you), limit your request rate, and comply with applicable law.
