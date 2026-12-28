// HTML/URL -> Markdown, written in Blueblood.
// usage: ./md URL
//        ./md          (HTML on stdin)

fn lower(c: int) -> int {
    if c >= 'A' { if c <= 'Z' { return c + 32 } }
    return c
}

// Does s, from position i, start with word? (ignores case)
fn starts(s: str, i: int, word: str) -> int {
    let k = 0
    while at(word, k) != 0 {
        if lower(at(s, i + k)) != at(word, k) { return 0 }
        k = k + 1
    }
    return 1
}

// Is the tag name at position i exactly this name?
fn tag(s: str, i: int, name: str) -> int {
    if starts(s, i, name) == 0 { return 0 }
    let c = at(s, i + len(name))
    if c == '>' { return 1 }
    if c == '/' { return 1 }
    if c <= ' ' { return 1 }
    return 0
}

// Position of the next word at or after i, or the end of s
fn find(s: str, i: int, word: str) -> int {
    while at(s, i) != 0 {
        if starts(s, i, word) == 1 { return i }
        i = i + 1
    }
    return i
}

// Position just after the next '>'
fn after(s: str, i: int) -> int {
    while at(s, i) != 0 {
        if at(s, i) == '>' { return i + 1 }
        i = i + 1
    }
    return i
}

// Closing tag to jump to if this element should be dropped, else ""
fn drop_until(s: str, i: int) -> str {
    if tag(s, i, "script") == 1 { return "</script" }
    if tag(s, i, "style") == 1 { return "</style" }
    if tag(s, i, "svg") == 1 { return "</svg" }
    if tag(s, i, "nav") == 1 { return "</nav" }
    if tag(s, i, "header") == 1 { return "</header" }
    if tag(s, i, "footer") == 1 { return "</footer" }
    if tag(s, i, "aside") == 1 { return "</aside" }
    if tag(s, i, "form") == 1 { return "</form" }
    if tag(s, i, "button") == 1 { return "</button" }
    if tag(s, i, "noscript") == 1 { return "</noscript" }
    if tag(s, i, "head") == 1 { return "</head" }
    return ""
}

fn heading(s: str, i: int) -> int {
    if lower(at(s, i)) != 'h' { return 0 }
    let d = at(s, i + 1)
    if d < '1' { return 0 }
    if d > '6' { return 0 }
    return d - '0'
}

fn block(s: str, i: int) -> int {
    if heading(s, i) > 0 { return 1 }
    if tag(s, i, "p") == 1 { return 1 }
    if tag(s, i, "div") == 1 { return 1 }
    if tag(s, i, "ul") == 1 { return 1 }
    if tag(s, i, "ol") == 1 { return 1 }
    if tag(s, i, "section") == 1 { return 1 }
    if tag(s, i, "blockquote") == 1 { return 1 }
    if tag(s, i, "table") == 1 { return 1 }
    return 0
}

// Write pending newlines, or one pending space
fn flush(lines: int, space: int, started: int) {
    if started == 0 { return 0 }
    if lines == 0 {
        if space == 1 { putc(' ') }
        return 0
    }
    while lines > 0 {
        putc('\n')
        lines = lines - 1
    }
}

// Does the link starting at i contain any visible text?
fn has_text(s: str, i: int) -> int {
    while at(s, i) != 0 {
        if starts(s, i, "</a") == 1 { return 0 }
        if at(s, i) == '<' {
            i = after(s, i)
        } else {
            if at(s, i) > ' ' { return 1 }
            i = i + 1
        }
    }
    return 0
}

// Position of the URL inside href="...", or 0
fn href(s: str, i: int) -> int {
    while at(s, i) != 0 {
        if at(s, i) == '>' { return 0 }
        if starts(s, i, " href=") == 1 { return i + 7 }
        i = i + 1
    }
    return 0
}

fn write_url(s: str, i: int) {
    while at(s, i) != 0 {
        if at(s, i) == '"' { return 0 }
        if at(s, i) == 39 { return 0 }
        putc(at(s, i))
        if starts(s, i, "&amp;") == 1 { i = i + 4 }
        i = i + 1
    }
}

// Decode a few common entities; returns the character or 0
fn entity(s: str, i: int) -> int {
    if starts(s, i, "&amp;") == 1 { return '&' }
    if starts(s, i, "&lt;") == 1 { return '<' }
    if starts(s, i, "&gt;") == 1 { return '>' }
    if starts(s, i, "&quot;") == 1 { return '"' }
    if starts(s, i, "&#39;") == 1 { return 39 }
    if starts(s, i, "&nbsp;") == 1 { return ' ' }
    return 0
}

fn convert(s: str) {
    let n = len(s)
    let i = 0
    let end = n

    // keep only <article> or <main> when the page has one
    let from = find(s, 0, "<article")
    let close = "</article"
    // several articles are usually teaser cards, so don't pick just one
    if from < n {
        if find(s, from + 1, "<article") < n { from = n }
    }
    if from == n {
        from = find(s, 0, "<main")
        close = "</main"
    }
    if from < n {
        i = from
        end = find(s, from, close)
    }

    let lines = 0
    let space = 0
    let started = 0
    let pre = 0
    let link = 0

    while i < end {
        let c = at(s, i)
        if c == '<' {
            if starts(s, i, "<!--") == 1 {
                i = find(s, i, "-->") + 3
            } else {
                let closing = 0
                let t = i + 1
                if at(s, t) == '/' {
                    closing = 1
                    t = t + 1
                }
                let next = after(s, i)
                let skip = drop_until(s, t)
                if closing == 0 {
                    if len(skip) > 0 {
                        next = after(s, find(s, next, skip))
                    }
                }
                if block(s, t) == 1 {
                    lines = 2
                    if closing == 0 {
                        let level = heading(s, t)
                        if level > 0 {
                            flush(lines, space, started)
                            while level > 0 {
                                putc('#')
                                level = level - 1
                            }
                            putc(' ')
                            lines = 0
                            space = 0
                            started = 1
                        }
                    }
                }
                if closing == 0 {
                    if tag(s, t, "br") == 1 { lines = 1 }
                    if tag(s, t, "li") == 1 {
                        flush(1, 0, started)
                        puts_raw("- ")
                        lines = 0
                        space = 0
                        started = 1
                    }
                }
                if tag(s, t, "pre") == 1 {
                    if closing == 0 {
                        flush(2, 0, started)
                        puts("```")
                        pre = 1
                        lines = 0
                        started = 1
                        if at(s, next) == '\n' { next = next + 1 }
                    } else {
                        putc('\n')
                        puts_raw("```")
                        pre = 0
                        lines = 2
                    }
                    space = 0
                }
                let mark = ""
                if tag(s, t, "strong") == 1 { mark = "**" }
                if tag(s, t, "b") == 1 { mark = "**" }
                if tag(s, t, "em") == 1 { mark = "*" }
                if tag(s, t, "i") == 1 { mark = "*" }
                if tag(s, t, "code") == 1 { mark = "`" }
                if pre == 0 {
                    if len(mark) > 0 {
                        if closing == 0 {
                            flush(lines, space, started)
                            lines = 0
                            space = 0
                            started = 1
                        }
                        puts_raw(mark)
                    }
                    if tag(s, t, "a") == 1 {
                        if closing == 0 {
                            link = href(s, t)
                            if link > 0 {
                                if at(s, link) == '#' { link = 0 }
                            }
                            if link > 0 {
                                if has_text(s, next) == 0 { link = 0 }
                            }
                            if link > 0 {
                                flush(lines, space, started)
                                putc('[')
                                lines = 0
                                space = 0
                                started = 1
                            }
                        } else {
                            if link > 0 {
                                puts_raw("](")
                                write_url(s, link)
                                putc(')')
                                link = 0
                            }
                        }
                    }
                }
                i = next
            }
        } else {
            let width = 1
            if c == '&' {
                let e = entity(s, i)
                if e != 0 {
                    c = e
                    width = after_semicolon(s, i) - i
                }
            }
            if pre == 1 {
                putc(c)
            } else {
                if c <= ' ' {
                    space = 1
                } else {
                    flush(lines, space, started)
                    putc(c)
                    lines = 0
                    space = 0
                    started = 1
                }
            }
            i = i + width
        }
    }
    putc('\n')
}

fn after_semicolon(s: str, i: int) -> int {
    while at(s, i) != ';' { i = i + 1 }
    return i + 1
}

fn puts_raw(s: str) {
    let i = 0
    while at(s, i) != 0 {
        putc(at(s, i))
        i = i + 1
    }
}

fn main() {
    let page = ""
    if argc() == 0 {
        page = read_input()
    } else {
        if argc() != 1 {
            puts("usage: ./md [URL]")
            return 2
        }
        page = fetch(arg(0))
    }
    if len(page) == 0 { return 1 }
    convert(page)
}
