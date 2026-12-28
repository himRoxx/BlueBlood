#!/bin/sh
# Autorotating proxy helper.
# Sources of proxies, first match wins:
#   PROXY          one proxy URL, used as-is
#   PROXIES        comma- or newline-separated list
#   PROXY_FILE     path to a list (default: ./proxies.txt next to this script)
#
# next_proxy prints the next proxy URL, or nothing when none are configured.
# proxy_count prints how many proxies are available.

proxy_dir=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
proxy_file=${PROXY_FILE:-$proxy_dir/proxies.txt}
proxy_state=${PROXY_STATE:-$proxy_dir/.proxy_index}

normalize_proxy() {
    p=$1
    [ -n "$p" ] || return 1
    case "$p" in
        http://*|https://*|socks5://*|socks5h://*|socks4://*)
            printf '%s\n' "$p"
            ;;
        *)
            printf 'http://%s\n' "$p"
            ;;
    esac
}

# Print configured proxies, one per line.
list_proxies() {
    if [ -n "${PROXY:-}" ]; then
        normalize_proxy "$PROXY"
        return
    fi
    if [ -n "${PROXIES:-}" ]; then
        printf '%s\n' "$PROXIES" | tr ',' '\n'
    elif [ -f "$proxy_file" ]; then
        cat "$proxy_file"
    fi | while IFS= read -r line || [ -n "$line" ]; do
        line=$(printf '%s' "$line" | sed 's/^[[:space:]]*//;s/[[:space:]]*$//')
        case "$line" in
            ''|\#*) continue ;;
        esac
        normalize_proxy "$line"
    done
}

proxy_count() {
    list_proxies | grep -c . || true
}

next_proxy() {
    list=$(list_proxies)
    [ -n "$list" ] || return 0
    count=$(printf '%s\n' "$list" | grep -c . || true)
    [ "$count" -gt 0 ] || return 0

    idx=0
    if [ -f "$proxy_state" ]; then
        idx=$(cat "$proxy_state" 2>/dev/null || echo 0)
    fi
    case "$idx" in
        ''|*[!0-9]*) idx=0 ;;
    esac
    idx=$((idx % count))
    printf '%s\n' "$((idx + 1))" > "$proxy_state"

    printf '%s\n' "$list" | sed -n "$((idx + 1))p"
}

# If this file is executed, print the next proxy.
if [ "$(basename "$0")" = "proxy.sh" ]; then
    case "${1:-next}" in
        next) next_proxy ;;
        count) proxy_count ;;
        list) list_proxies ;;
        *)
            echo "usage: ./proxy.sh [next|count|list]" >&2
            exit 2
            ;;
    esac
fi
