#!/bin/sh
# usage: ./get.sh --show [--depth N] URL
# Discovers links on each rendered page and follows same-host URLs up to --depth.
# Depth 0 fetches only the seed URL. Markdown is printed when --show is set.

show=0
depth=0
url=

usage() {
    echo "usage: ./get.sh --show [--depth N] URL" >&2
    exit 2
}

while [ $# -gt 0 ]; do
    case "$1" in
        --show|-s) show=1 ;;
        --depth)
            shift
            [ $# -gt 0 ] || usage
            depth=$1
            ;;
        --depth=*) depth=${1#--depth=} ;;
        http://*|https://*)
            [ -z "$url" ] || usage
            url=$1
            ;;
        *) usage ;;
    esac
    shift
done

[ -n "$url" ] || usage
case "$depth" in
    ''|*[!0-9]*) usage ;;
esac

dir=$(cd "$(dirname "$0")" && pwd)
MIN=${MIN:-1000}
MAX_PAGES=${MAX_PAGES:-50}

blocked() {
    [ "$(printf '%s' "$1" | wc -c)" -lt 3000 ] &&
    printf '%s' "$1" | grep -qiE "enable javascript|verify (that )?you are (a )?human|just a moment|verifying your browser"
}

good() {
    [ "$(printf '%s' "$1" | wc -c)" -ge "$MIN" ]
}

scheme_host() {
    printf '%s\n' "$1" | sed -n 's|^\(https\?://[^/]*\).*|\1|p'
}

host_of() {
    scheme_host "$1" | sed 's|^https\?://||'
}

strip_fragment() {
    printf '%s\n' "$1" | sed 's|#.*||'
}

# Collapse /./ and /../ in an absolute URL path.
normalize_url() {
    printf '%s\n' "$1" | sed 's|[?#].*||' | {
        IFS= read -r raw
        origin=$(scheme_host "$raw")
        path=${raw#"$origin"}
        [ -n "$path" ] || path=/
        oldifs=$IFS
        IFS=/
        out=
        for part in $path; do
            case "$part" in
                ''|.) ;;
                ..)
                    out=$(printf '%s' "$out" | sed 's|/[^/]*$||')
                    ;;
                *) out=$out/$part ;;
            esac
        done
        IFS=$oldifs
        [ -n "$out" ] || out=/
        printf '%s%s\n' "$origin" "$out"
    }
}

resolve_url() {
    base=$1
    href=$(strip_fragment "$2")
    href=$(printf '%s' "$href" | sed 's/^[[:space:]]*//;s/[[:space:]]*$//')
    [ -n "$href" ] || return 0
    case "$href" in
        javascript:*|mailto:*|tel:*|data:*|about:*) return 0 ;;
        http://*|https://*) normalize_url "$href" ;;
        //*)
            scheme=$(printf '%s\n' "$base" | sed -n 's|^\(https\?\):.*|\1|p')
            normalize_url "$scheme:$href"
            ;;
        /*) normalize_url "$(scheme_host "$base")$href" ;;
        *)
            basepath=$(printf '%s\n' "$base" | sed 's|[?#].*||;s|/[^/]*$|/|')
            case "$basepath" in
                http://*|https://*) ;;
                *) basepath=$(scheme_host "$base")/ ;;
            esac
            normalize_url "$basepath$href"
            ;;
    esac
}

discover_urls() {
    page_url=$1
    html=$2
    seed_host=$3
    printf '%s' "$html" | tr '\n' ' ' |
    grep -oiE 'href[[:space:]]*=[[:space:]]*("[^"]*"|'\''[^'\'']*'\''|[^[:space:]>]+)' |
    sed -e 's/^[Hh][Rr][Ee][Ff][[:space:]]*=[[:space:]]*//' \
        -e 's/^"//' -e 's/"$//' -e "s/^'//" -e "s/'$//" |
    while IFS= read -r href; do
        abs=$(resolve_url "$page_url" "$href")
        [ -n "$abs" ] || continue
        case "$abs" in
            http://*|https://*) ;;
            *) continue ;;
        esac
        case "$abs" in
            *.pdf|*.jpg|*.jpeg|*.png|*.gif|*.svg|*.webp|*.zip|*.css|*.js|*.ico) continue ;;
        esac
        [ "$(host_of "$abs")" = "$seed_host" ] || continue
        printf '%s\n' "$abs"
    done | sort -u
}

seen_has() {
    printf '%s\n' "$seen" | grep -Fxq "$1"
}

fetch_html() {
    target=$1
    tries=$("$dir/proxy.sh" count)
    [ "$tries" -gt 0 ] || tries=1
    max=${PROXY_RETRIES:-$tries}
    [ "$max" -gt 0 ] || max=1
    [ "$max" -lt "$tries" ] || max=$tries

    n=0
    while [ "$n" -lt "$max" ]; do
        html=$(sh "$dir/r2" --html "$target"; printf x)
        html=${html%x}
        [ -n "$html" ] && return 0
        n=$((n + 1))
    done
    html=
    return 1
}

enqueue() {
    next=$1
    next_depth=$2
    seen_has "$next" && return 0
    seen=$(printf '%s\n%s' "$seen" "$next")
    if [ -n "$queue" ]; then
        queue=$(printf '%s\n%s\t%s' "$queue" "$next_depth" "$next")
    else
        queue=$(printf '%s\t%s' "$next_depth" "$next")
    fi
}

seed_host=$(host_of "$url")
[ -n "$seed_host" ] || usage

url=$(normalize_url "$url")
queue=$(printf '0\t%s' "$url")
seen=$url
pages=0
failed=0

while [ -n "$queue" ]; do
    item=$(printf '%s\n' "$queue" | sed -n '1p')
    queue=$(printf '%s\n' "$queue" | sed '1d;/^$/d')
    current_depth=$(printf '%s\n' "$item" | cut -f1)
    current=$(printf '%s\n' "$item" | cut -f2-)

    [ "$pages" -lt "$MAX_PAGES" ] || break

    if ! fetch_html "$current"; then
        echo "get.sh: failed $current" >&2
        failed=1
        continue
    fi

    content=$(printf '%s' "$html" | "$dir/md"; printf x)
    content=${content%x}

    if blocked "$content"; then
        echo "get.sh: $current returned a bot check, not the page" >&2
        failed=1
        continue
    fi

    if [ "$current_depth" -eq 0 ]; then
        good "$content" || {
            echo "get.sh: could not render enough content" >&2
            exit 1
        }
    fi
    [ -n "$content" ] || continue

    pages=$((pages + 1))
    if [ "$show" -eq 1 ]; then
        if [ "$depth" -gt 0 ]; then
            printf '# %s\n\n' "$current"
        fi
        printf '%s\n' "$content"
    else
        echo "rendered $current depth=$current_depth ($(printf '%s' "$content" | wc -c) bytes); pass --show to print content" >&2
    fi

    if [ "$current_depth" -lt "$depth" ]; then
        discovered=$(discover_urls "$current" "$html" "$seed_host")
        oldifs=$IFS
        IFS='
'
        for next in $discovered; do
            enqueue "$next" $((current_depth + 1))
        done
        IFS=$oldifs
    fi
done

[ "$pages" -gt 0 ] || {
    echo "get.sh: could not render enough content" >&2
    exit 1
}
exit $failed
