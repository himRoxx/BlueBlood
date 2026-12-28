#!/bin/sh
# docker run --rm blueblood --show https://example.com
# docker run --rm blueblood --show --depth 1 https://example.com
# docker run --rm blueblood health https://example.com
# docker run --rm blueblood md https://example.com
# docker run --rm -i blueblood mcp
set -e

if [ $# -eq 0 ]; then
    echo "usage: docker run --rm blueblood --show [--depth N] URL" >&2
    echo "       docker run --rm blueblood health URL..." >&2
    echo "       docker run --rm blueblood md URL" >&2
    exit 2
fi

case "$1" in
    --show|-s|--depth|--depth=*|http://*|https://*|get)
        if [ "$1" = "get" ]; then
            shift
        fi
        exec ./get.sh "$@"
        ;;
    serve)
        exec python3 ./serve.py
        ;;
    mcp)
        exec python3 ./mcp_server.py
        ;;
    health|md|hello|bbc|proxy.sh|render)
        cmd=$1
        shift
        exec "./$cmd" "$@"
        ;;
    *)
        echo "docker-entrypoint: expected --show [--depth N] URL, or a command (get, health, md, hello)" >&2
        exit 2
        ;;
esac
