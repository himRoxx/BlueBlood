// The Blueblood compiler, written in Blueblood.
// usage: ./bbc < file.bb > file.s && as file.s runtime.s -o file.o && ld file.o -o file

// token kinds
fn NUM() -> int { return 1 }
fn NAME() -> int { return 2 }
fn STR() -> int { return 3 }
fn CHR() -> int { return 4 }
fn OP() -> int { return 5 }

fn digit(c: int) -> int {
    if c >= '0' { if c <= '9' { return 1 } }
    return 0
}

fn letter(c: int) -> int {
    if c >= 'a' { if c <= 'z' { return 1 } }
    if c >= 'A' { if c <= 'Z' { return 1 } }
    if c == '_' { return 1 }
    return 0
}

fn word(c: int) -> int {
    if digit(c) == 1 { return 1 }
    return letter(c)
}

fn single_op(c: int) -> int {
    let ops = "-+*/%<>=(){},:"
    let i = 0
    while at(ops, i) != 0 {
        if at(ops, i) == c { return 1 }
        i = i + 1
    }
    return 0
}

fn double_op(c: int, d: int) -> int {
    if c == '-' { if d == '>' { return 1 } }
    if d == '=' {
        if c == '=' { return 1 }
        if c == '!' { return 1 }
        if c == '<' { return 1 }
        if c == '>' { return 1 }
    }
    return 0
}

// Length of a quoted literal starting at i, or 0 if it never closes
fn quoted(src: str, i: int) -> int {
    let q = at(src, i)
    let j = i + 1
    while at(src, j) != 0 {
        if at(src, j) == '\n' { return 0 }
        if at(src, j) == q { return j - i + 1 }
        if q == 39 {
            if at(src, j) == 92 { j = j + 1 }
        }
        j = j + 1
    }
    return 0
}

// Each token takes 4 cells: kind, start, length, line
fn add(toks: int, n: int, kind: int, start: int, length: int, line: int) {
    store(toks, n * 4, kind)
    store(toks, n * 4 + 1, start)
    store(toks, n * 4 + 2, length)
    store(toks, n * 4 + 3, line)
}

// Fills toks and returns the number of tokens, or -line on a bad character
fn lex(src: str, toks: int) -> int {
    let i = 0
    let n = 0
    let line = 1
    while at(src, i) != 0 {
        let c = at(src, i)
        let start = i
        let kind = 0
        if c <= ' ' {
            if c == '\n' { line = line + 1 }
            i = i + 1
        } else {
            let comment = 0
            if c == '/' { if at(src, i + 1) == '/' { comment = 1 } }
            if comment == 1 {
                while at(src, i) != '\n' {
                    i = i + 1
                    if at(src, i) == 0 { return n }
                }
            } else {
                if digit(c) == 1 {
                    kind = NUM()
                    while digit(at(src, i)) == 1 { i = i + 1 }
                }
                if letter(c) == 1 {
                    kind = NAME()
                    while word(at(src, i)) == 1 { i = i + 1 }
                }
                if c == '"' {
                    kind = STR()
                    i = i + quoted(src, i)
                }
                if c == 39 {
                    kind = CHR()
                    i = i + quoted(src, i)
                }
                if kind == 0 {
                    if double_op(c, at(src, i + 1)) == 1 {
                        kind = OP()
                        i = i + 2
                    } else {
                        if single_op(c) == 1 {
                            kind = OP()
                            i = i + 1
                        }
                    }
                }
                if i == start { return 0 - line }
                add(toks, n, kind, start, i - start, line)
                n = n + 1
            }
        }
    }
    return n
}

// ---------- Parser ----------
// Parser state p: cell 0 source, 1 tokens, 2 token count, 3 position.
// A node is 5 cells: kind, a, b, c, next. Lists are linked through "next"; 0 ends a list.
// Names, numbers and operators are stored as token numbers.

fn N_NUM() -> int { return 1 }
fn N_STR() -> int { return 2 }
fn N_VAR() -> int { return 3 }
fn N_CALL() -> int { return 4 }
fn N_BIN() -> int { return 5 }
fn N_NEG() -> int { return 6 }
fn N_LET() -> int { return 7 }
fn N_SET() -> int { return 8 }
fn N_RETURN() -> int { return 9 }
fn N_WHILE() -> int { return 10 }
fn N_IF() -> int { return 11 }
fn N_EXPR() -> int { return 12 }
fn N_FN() -> int { return 13 }
fn N_PARAM() -> int { return 14 }

fn node(kind: int, a: int, b: int, c: int) -> int {
    let n = alloc(5)
    store(n, 0, kind)
    store(n, 1, a)
    store(n, 2, b)
    store(n, 3, c)
    return n
}

// Appends item to the list held in box (cell 0 first, cell 1 last)
fn append(box: int, item: int) {
    if load(box, 0) == 0 {
        store(box, 0, item)
    } else {
        store(load(box, 1), 4, item)
    }
    store(box, 1, item)
}

fn kind_at(p: int, t: int) -> int {
    if t >= load(p, 2) { return 0 }
    return load(load(p, 1), t * 4)
}

// Is token number t exactly this text?
fn is(p: int, t: int, text: str) -> int {
    if t >= load(p, 2) { return 0 }
    let toks = load(p, 1)
    let start = load(toks, t * 4 + 1)
    let length = load(toks, t * 4 + 2)
    if length != len(text) { return 0 }
    let i = 0
    while i < length {
        if at(load(p, 0), start + i) != at(text, i) { return 0 }
        i = i + 1
    }
    return 1
}

fn peek(p: int, text: str) -> int { return is(p, load(p, 3), text) }

fn advance(p: int) -> int {
    let t = load(p, 3)
    store(p, 3, t + 1)
    return t
}

fn eputs(s: str) {
    let i = 0
    while at(s, i) != 0 {
        eputc(at(s, i))
        i = i + 1
    }
}

fn eputn(n: int) {
    if n >= 10 { eputn(n / 10) }
    eputc('0' + n % 10)
}

fn error(p: int, expected: str) {
    let t = load(p, 3)
    if t >= load(p, 2) { t = load(p, 2) - 1 }
    let line = 1
    if t >= 0 { line = load(load(p, 1), t * 4 + 3) }
    eputs("bbc: line ")
    eputn(line)
    eputs(": expected ")
    eputs(expected)
    eputc('\n')
    exit(1)
}

fn eat(p: int, text: str) {
    if peek(p, text) == 0 { error(p, text) }
    advance(p)
}

fn name(p: int) -> int {
    let t = load(p, 3)
    if kind_at(p, t) != NAME() { error(p, "a name") }
    if is(p, t, "fn") == 1 { error(p, "a name") }
    if is(p, t, "let") == 1 { error(p, "a name") }
    if is(p, t, "if") == 1 { error(p, "a name") }
    if is(p, t, "else") == 1 { error(p, "a name") }
    if is(p, t, "while") == 1 { error(p, "a name") }
    if is(p, t, "return") == 1 { error(p, "a name") }
    if is(p, t, "int") == 1 { error(p, "a name") }
    if is(p, t, "str") == 1 { error(p, "a name") }
    return advance(p)
}

fn type_name(p: int) {
    if peek(p, "int") == 1 {
        advance(p)
    } else {
        if peek(p, "str") == 0 { error(p, "int or str") }
        advance(p)
    }
}

fn precedence(p: int) -> int {
    if peek(p, "==") == 1 { return 1 }
    if peek(p, "!=") == 1 { return 1 }
    if peek(p, "<") == 1 { return 1 }
    if peek(p, ">") == 1 { return 1 }
    if peek(p, "<=") == 1 { return 1 }
    if peek(p, ">=") == 1 { return 1 }
    if peek(p, "+") == 1 { return 2 }
    if peek(p, "-") == 1 { return 2 }
    if peek(p, "*") == 1 { return 3 }
    if peek(p, "/") == 1 { return 3 }
    if peek(p, "%") == 1 { return 3 }
    return 0
}

fn expr(p: int, level: int) -> int {
    let left = atom(p)
    while precedence(p) >= level {
        let prec = precedence(p)
        let op = advance(p)
        let right = expr(p, prec + 1)
        left = node(N_BIN(), op, left, right)
    }
    return left
}

fn atom(p: int) -> int {
    let t = load(p, 3)
    if kind_at(p, t) == NUM() { return node(N_NUM(), advance(p), 0, 0) }
    if kind_at(p, t) == CHR() { return node(N_NUM(), advance(p), 0, 0) }
    if kind_at(p, t) == STR() { return node(N_STR(), advance(p), 0, 0) }
    if peek(p, "-") == 1 {
        advance(p)
        return node(N_NEG(), atom(p), 0, 0)
    }
    if peek(p, "(") == 1 {
        advance(p)
        let e = expr(p, 1)
        eat(p, ")")
        return e
    }
    let id = name(p)
    if peek(p, "(") == 0 { return node(N_VAR(), id, 0, 0) }
    advance(p)
    let args = alloc(2)
    while peek(p, ")") == 0 {
        append(args, expr(p, 1))
        if peek(p, ")") == 0 { eat(p, ",") }
    }
    advance(p)
    return node(N_CALL(), id, load(args, 0), 0)
}

fn statement(p: int) -> int {
    if peek(p, "let") == 1 {
        advance(p)
        let id = name(p)
        eat(p, "=")
        return node(N_LET(), id, expr(p, 1), 0)
    }
    if peek(p, "return") == 1 {
        advance(p)
        return node(N_RETURN(), expr(p, 1), 0, 0)
    }
    if peek(p, "while") == 1 {
        advance(p)
        let cond = expr(p, 1)
        return node(N_WHILE(), cond, block(p), 0)
    }
    if peek(p, "if") == 1 {
        advance(p)
        let test = expr(p, 1)
        let then = block(p)
        let other = 0
        if peek(p, "else") == 1 {
            advance(p)
            other = block(p)
        }
        return node(N_IF(), test, then, other)
    }
    let t = load(p, 3)
    if kind_at(p, t) == NAME() {
        if is(p, t + 1, "=") == 1 {
            let target = name(p)
            eat(p, "=")
            return node(N_SET(), target, expr(p, 1), 0)
        }
    }
    return node(N_EXPR(), expr(p, 1), 0, 0)
}

fn block(p: int) -> int {
    eat(p, "{")
    let list = alloc(2)
    while peek(p, "}") == 0 { append(list, statement(p)) }
    advance(p)
    return load(list, 0)
}

fn function(p: int) -> int {
    eat(p, "fn")
    let id = name(p)
    eat(p, "(")
    let params = alloc(2)
    let count = 0
    while peek(p, ")") == 0 {
        append(params, node(N_PARAM(), name(p), 0, 0))
        count = count + 1
        eat(p, ":")
        type_name(p)
        if peek(p, ")") == 0 { eat(p, ",") }
    }
    advance(p)
    if peek(p, "->") == 1 {
        advance(p)
        type_name(p)
    }
    if count > 6 { error(p, "at most 6 parameters") }
    return node(N_FN(), id, load(params, 0), block(p))
}

fn program(p: int) -> int {
    let list = alloc(2)
    while load(p, 3) < load(p, 2) { append(list, function(p)) }
    return load(list, 0)
}

// ---------- Code generator ----------
// State g: cell 0 parser, 1 variable names (token numbers), 2 variable count,
// 3 label counter, 4 first function.

fn out(s: str) {
    let i = 0
    while at(s, i) != 0 {
        putc(at(s, i))
        i = i + 1
    }
}

fn outn(n: int) {
    if n >= 10 { outn(n / 10) }
    putc('0' + n % 10)
}

fn text(p: int, t: int) {
    let toks = load(p, 1)
    let i = load(toks, t * 4 + 1)
    let end = i + load(toks, t * 4 + 2)
    while i < end {
        putc(at(load(p, 0), i))
        i = i + 1
    }
}

fn fail(g: int, what: str, t: int) {
    let p = load(g, 0)
    let toks = load(p, 1)
    eputs("bbc: line ")
    eputn(load(toks, t * 4 + 3))
    eputs(": ")
    eputs(what)
    eputc(' ')
    let i = load(toks, t * 4 + 1)
    let end = i + load(toks, t * 4 + 2)
    while i < end {
        eputc(at(load(p, 0), i))
        i = i + 1
    }
    eputc('\n')
    exit(1)
}

fn same(p: int, a: int, b: int) -> int {
    let toks = load(p, 1)
    let length = load(toks, a * 4 + 2)
    if length != load(toks, b * 4 + 2) { return 0 }
    let x = load(toks, a * 4 + 1)
    let y = load(toks, b * 4 + 1)
    let i = 0
    while i < length {
        if at(load(p, 0), x + i) != at(load(p, 0), y + i) { return 0 }
        i = i + 1
    }
    return 1
}

// Slot number (from 1) of a variable, or 0 if unknown
fn lookup(g: int, t: int) -> int {
    let i = 0
    while i < load(g, 2) {
        if same(load(g, 0), load(load(g, 1), i), t) == 1 { return i + 1 }
        i = i + 1
    }
    return 0
}

fn declare(g: int, t: int) {
    if lookup(g, t) == 0 {
        store(load(g, 1), load(g, 2), t)
        store(g, 2, load(g, 2) + 1)
    }
}

// mov between rax (or a register) and a variable's stack slot
fn slot(g: int, t: int) {
    let n = lookup(g, t)
    if n == 0 { fail(g, "unknown variable", t) }
    out("[rbp-")
    outn(n * 8)
    out("]")
}

fn builtin_arity(p: int, t: int) -> int {
    if is(p, t, "print") == 1 { return 1 }
    if is(p, t, "puts") == 1 { return 1 }
    if is(p, t, "check") == 1 { return 1 }
    if is(p, t, "argc") == 1 { return 0 }
    if is(p, t, "arg") == 1 { return 1 }
    if is(p, t, "len") == 1 { return 1 }
    if is(p, t, "at") == 1 { return 2 }
    if is(p, t, "putc") == 1 { return 1 }
    if is(p, t, "eputc") == 1 { return 1 }
    if is(p, t, "fetch") == 1 { return 1 }
    if is(p, t, "alloc") == 1 { return 1 }
    if is(p, t, "load") == 1 { return 2 }
    if is(p, t, "store") == 1 { return 3 }
    if is(p, t, "read_input") == 1 { return 0 }
    if is(p, t, "exit") == 1 { return 1 }
    return 0 - 1
}

fn length_of(list: int) -> int {
    let n = 0
    while list != 0 {
        n = n + 1
        list = load(list, 4)
    }
    return n
}

fn pop_register(i: int) {
    if i == 0 { puts("    pop rdi") }
    if i == 1 { puts("    pop rsi") }
    if i == 2 { puts("    pop rdx") }
    if i == 3 { puts("    pop rcx") }
    if i == 4 { puts("    pop r8") }
    if i == 5 { puts("    pop r9") }
}

fn char_value(p: int, t: int) -> int {
    let src = load(p, 0)
    let i = load(load(p, 1), t * 4 + 1) + 1
    let c = at(src, i)
    if c != 92 { return c }
    if at(src, i + 1) == 39 {
        if load(load(p, 1), t * 4 + 2) == 3 { return 92 }
    }
    c = at(src, i + 1)
    if c == 'n' { return 10 }
    if c == 't' { return 9 }
    if c == 'r' { return 13 }
    return c
}

fn gen_call(g: int, n: int) {
    let p = load(g, 0)
    let t = load(n, 1)
    let want = builtin_arity(p, t)
    let user = 0
    if want < 0 {
        user = 1
        let f = load(g, 4)
        while f != 0 {
            if same(p, load(f, 1), t) == 1 { want = length_of(load(f, 2)) }
            f = load(f, 4)
        }
    }
    if want < 0 { fail(g, "unknown function", t) }
    if length_of(load(n, 2)) != want { fail(g, "wrong number of arguments for", t) }
    let a = load(n, 2)
    while a != 0 {
        gen_expr(g, a)
        puts("    push rax")
        a = load(a, 4)
    }
    while want > 0 {
        want = want - 1
        pop_register(want)
    }
    out("    call bb_")
    if user == 1 { out("fn_") }
    text(p, t)
    putc('\n')
}

// Leaves the result in rax
fn gen_expr(g: int, n: int) {
    let p = load(g, 0)
    let kind = load(n, 0)
    let t = load(n, 1)
    if kind == N_NUM() {
        out("    mov rax, ")
        if kind_at(p, t) == CHR() { outn(char_value(p, t)) } else { text(p, t) }
        putc('\n')
    }
    if kind == N_STR() {
        out("    lea rax, [rip+bb_str_")
        outn(t)
        puts("]")
    }
    if kind == N_VAR() {
        out("    mov rax, ")
        slot(g, t)
        putc('\n')
    }
    if kind == N_CALL() { gen_call(g, n) }
    if kind == N_NEG() {
        gen_expr(g, load(n, 1))
        puts("    neg rax")
    }
    if kind == N_BIN() {
        gen_expr(g, load(n, 2))
        puts("    push rax")
        gen_expr(g, load(n, 3))
        puts("    mov rcx, rax")
        puts("    pop rax")
        gen_op(p, t)
    }
}

fn compare(set: str) {
    puts("    cmp rax, rcx")
    out("    ")
    out(set)
    puts(" al")
    puts("    movzx rax, al")
}

fn gen_op(p: int, t: int) {
    if is(p, t, "+") == 1 { puts("    add rax, rcx") }
    if is(p, t, "-") == 1 { puts("    sub rax, rcx") }
    if is(p, t, "*") == 1 { puts("    imul rax, rcx") }
    if is(p, t, "/") == 1 {
        puts("    cqo")
        puts("    idiv rcx")
    }
    if is(p, t, "%") == 1 {
        puts("    cqo")
        puts("    idiv rcx")
        puts("    mov rax, rdx")
    }
    if is(p, t, "==") == 1 { compare("sete") }
    if is(p, t, "!=") == 1 { compare("setne") }
    if is(p, t, "<") == 1 { compare("setl") }
    if is(p, t, ">") == 1 { compare("setg") }
    if is(p, t, "<=") == 1 { compare("setle") }
    if is(p, t, ">=") == 1 { compare("setge") }
}

fn new_label(g: int) -> int {
    store(g, 3, load(g, 3) + 1)
    return load(g, 3)
}

fn jump(op: str, label: int) {
    out(op)
    out(" .L")
    outn(label)
    putc('\n')
}

fn mark(label: int) {
    out(".L")
    outn(label)
    puts(":")
}

fn gen_list(g: int, n: int) {
    while n != 0 {
        gen_statement(g, n)
        n = load(n, 4)
    }
}

fn gen_statement(g: int, n: int) {
    let kind = load(n, 0)
    if kind == N_LET() {
        gen_expr(g, load(n, 2))
        declare(g, load(n, 1))
        out("    mov ")
        slot(g, load(n, 1))
        puts(", rax")
    }
    if kind == N_SET() {
        gen_expr(g, load(n, 2))
        out("    mov ")
        slot(g, load(n, 1))
        puts(", rax")
    }
    if kind == N_RETURN() {
        gen_expr(g, load(n, 1))
        puts("    leave")
        puts("    ret")
    }
    if kind == N_EXPR() { gen_expr(g, load(n, 1)) }
    if kind == N_IF() {
        let other = new_label(g)
        let done = new_label(g)
        gen_expr(g, load(n, 1))
        puts("    test rax, rax")
        jump("    jz", other)
        gen_list(g, load(n, 2))
        jump("    jmp", done)
        mark(other)
        gen_list(g, load(n, 3))
        mark(done)
    }
    if kind == N_WHILE() {
        let top = new_label(g)
        let stop = new_label(g)
        mark(top)
        gen_expr(g, load(n, 1))
        puts("    test rax, rax")
        jump("    jz", stop)
        gen_list(g, load(n, 2))
        jump("    jmp", top)
        mark(stop)
    }
}

// Upper bound on the variables a block declares
fn count_lets(n: int) -> int {
    let total = 0
    while n != 0 {
        let kind = load(n, 0)
        if kind == N_LET() { total = total + 1 }
        if kind == N_WHILE() { total = total + count_lets(load(n, 2)) }
        if kind == N_IF() { total = total + count_lets(load(n, 2)) + count_lets(load(n, 3)) }
        n = load(n, 4)
    }
    return total
}

fn gen_function(g: int, f: int) {
    let p = load(g, 0)
    store(g, 2, 0)
    let slots = length_of(load(f, 2)) + count_lets(load(f, 3))
    out("bb_fn_")
    text(p, load(f, 1))
    puts(":")
    puts("    push rbp")
    puts("    mov rbp, rsp")
    out("    sub rsp, ")
    outn((slots + 1) / 2 * 16)
    putc('\n')
    let param = load(f, 2)
    let i = 0
    while param != 0 {
        declare(g, load(param, 1))
        out("    mov ")
        slot(g, load(param, 1))
        if i == 0 { puts(", rdi") }
        if i == 1 { puts(", rsi") }
        if i == 2 { puts(", rdx") }
        if i == 3 { puts(", rcx") }
        if i == 4 { puts(", r8") }
        if i == 5 { puts(", r9") }
        i = i + 1
        param = load(param, 4)
    }
    gen_list(g, load(f, 3))
    puts("    xor eax, eax")
    puts("    leave")
    puts("    ret")
}

fn gen_strings(p: int) {
    puts(".data")
    let t = 0
    while t < load(p, 2) {
        if kind_at(p, t) == STR() {
            out("bb_str_")
            outn(t)
            out(": .byte ")
            let i = load(load(p, 1), t * 4 + 1) + 1
            let end = i + load(load(p, 1), t * 4 + 2) - 2
            while i < end {
                outn(at(load(p, 0), i))
                putc(',')
                i = i + 1
            }
            puts("0")
        }
        t = t + 1
    }
}

fn check_functions(g: int) {
    let p = load(g, 0)
    let found = 0
    let f = load(g, 4)
    while f != 0 {
        let t = load(f, 1)
        if builtin_arity(p, t) >= 0 { fail(g, "function is already defined:", t) }
        let other = load(f, 4)
        while other != 0 {
            if same(p, t, load(other, 1)) == 1 { fail(g, "function is already defined:", t) }
            other = load(other, 4)
        }
        if is(p, t, "main") == 1 {
            if load(f, 2) == 0 { found = 1 }
        }
        f = load(f, 4)
    }
    if found == 0 {
        eputs("bbc: need a 'fn main()' with no parameters")
        eputc('\n')
        exit(1)
    }
}

fn main() {
    let src = read_input()
    let toks = alloc(400000)
    let n = lex(src, toks)
    if n < 0 {
        eputs("bbc: bad token on line ")
        eputn(0 - n)
        eputc('\n')
        return 1
    }
    let p = alloc(4)
    store(p, 0, src)
    store(p, 1, toks)
    store(p, 2, n)
    let g = alloc(5)
    store(g, 0, p)
    store(g, 1, alloc(1000))
    store(g, 4, program(p))
    check_functions(g)

    puts(".intel_syntax noprefix")
    puts(".text")
    puts(".global _start")
    puts("_start:")
    puts("    mov [rip+bb_stack], rsp")
    puts("    mov rax, [rsp]")
    puts("    lea rax, [rsp+rax*8+16]")
    puts("    mov [rip+bb_env], rax")
    puts("    call bb_fn_main")
    puts("    mov edi, eax")
    puts("    mov eax, 60")
    puts("    syscall")
    let f = load(g, 4)
    while f != 0 {
        gen_function(g, f)
        f = load(f, 4)
    }
    gen_strings(p)
}
