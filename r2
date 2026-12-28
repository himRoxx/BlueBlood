#!/bin/sh
# r2 [--html] URL: rendered page. Default output is Markdown; --html prints rendered HTML.
dir=$(cd "$(dirname "$0")" && pwd)
html=0
if [ "$1" = "--html" ]; then
    html=1
    shift
fi
[ $# -eq 1 ] || { echo "usage: ./r2 [--html] URL" >&2; exit 2; }

# Use a caller-selected proxy, otherwise rotate to the next configured one.
if [ -z "${BB_PROXY:-}" ]; then
    BB_PROXY=$("$dir/proxy.sh" next)
fi

ulimit -v 1000000 # KB: a runaway page fails instead of taking the machine's memory

timeout=${BB_TIMEOUT:-180} # seconds; high because proof-of-work checks can be slow

if [ -n "$BB_PROXY" ]; then
    dump=$("$dir/render" --quiet --proxy "$BB_PROXY" fetch "$1" --dump html --wait-until networkidle0 --timeout "$timeout" 2>/dev/null) || exit 1
else
    dump=$("$dir/render" --quiet fetch "$1" --dump html --wait-until networkidle0 --timeout "$timeout" 2>/dev/null) || exit 1
fi

if [ "$html" -eq 1 ]; then
    printf '%s' "$dump"
else
    printf '%s' "$dump" | "$dir/md" 2>/dev/null
fi
