#!/usr/bin/env python3
"""Blueblood compiler v0.1: source -> x86-64 Linux assembly -> binary."""
import re, subprocess, sys

def fail(msg):
    sys.exit(f"bbc: error: {msg}")

# ---------- Lexer ----------
TOKEN = re.compile(r'(?P<skip>\s+|//[^\n]*)|(?P<str>"[^"\n]*")|(?P<num>\d+)|(?P<name>[A-Za-z_]\w*)'
                   r"|(?P<op>->|==|!=|<=|>=|[-+*/%<>=(){},:])|(?P<chr>'\\?.')|(?P<bad>.)")

def lex(src):
    out, line = [], 1
    for m in TOKEN.finditer(src):
        kind, text = m.lastgroup, m.group()
        if kind == "bad":
            fail(f"line {line}: unexpected character {text!r}")
        if kind == "chr":
            body = text[1:-1]
            kind, text = "num", str(ord({"\\n": "\n", "\\t": "\t", "\\r": "\r"}.get(body, body[-1])))
        if kind != "skip":
            out.append((kind, text, line))
        line += text.count("\n")
    return out + [("eof", "<end>", line)]

# ---------- Parser ----------
PREC = {"==": 1, "!=": 1, "<": 1, ">": 1, "<=": 1, ">=": 1,
        "+": 2, "-": 2, "*": 3, "/": 3, "%": 3}
KEYWORDS = {"fn", "let", "if", "else", "while", "return", "int", "str"}
BUILTINS = {"print": 1, "puts": 1, "check": 1, "argc": 0, "arg": 1,
            "len": 1, "at": 2, "putc": 1, "fetch": 1,
            "alloc": 1, "load": 2, "store": 3, "read_input": 0,
            "exit": 1, "eputc": 1}

class Parser:
    def __init__(self, toks):
        self.toks, self.i = toks, 0

    def peek(self):
        return self.toks[self.i][1]

    def next(self):
        t = self.toks[self.i]
        self.i += 1
        return t

    def error(self, what):
        fail(f"line {self.toks[self.i][2]}: expected {what}, found {self.peek()!r}")

    def eat(self, text):
        if self.peek() != text:
            self.error(repr(text))
        self.next()

    def name(self):
        if self.toks[self.i][0] != "name" or self.peek() in KEYWORDS:
            self.error("a name")
        return self.next()[1]

    def program(self):
        fns = {}
        while self.peek() != "<end>":
            self.eat("fn")
            name = self.name()
            if name in fns or name in BUILTINS:
                fail(f"function {name!r} is already defined")
            self.eat("(")
            params = []
            while self.peek() != ")":
                params.append(self.name()); self.eat(":"); self.type()
                if self.peek() != ")":
                    self.eat(",")
            self.eat(")")
            if self.peek() == "->":
                self.next(); self.type()
            if len(params) > 6:
                fail(f"{name}: at most 6 parameters")
            fns[name] = (params, self.block())
        return fns

    def type(self):
        if self.peek() not in ("int", "str"):
            self.error("'int' or 'str'")
        self.next()

    def block(self):
        self.eat("{")
        stmts = []
        while self.peek() != "}":
            stmts.append(self.statement())
        self.eat("}")
        return stmts

    def statement(self):
        word = self.peek()
        if word == "let":
            self.next(); n = self.name(); self.eat("=")
            return ("let", n, self.expr())
        if word == "return":
            self.next()
            return ("return", self.expr())
        if word == "while":
            self.next()
            return ("while", self.expr(), self.block())
        if word == "if":
            self.next()
            cond, then, other = self.expr(), self.block(), []
            if self.peek() == "else":
                self.next(); other = self.block()
            return ("if", cond, then, other)
        if self.toks[self.i][0] == "name" and self.toks[self.i + 1][1] == "=":
            n = self.name(); self.eat("=")
            return ("set", n, self.expr())
        return ("expr", self.expr())

    def expr(self, level=1):
        left = self.atom()
        while PREC.get(self.peek(), 0) >= level:
            op = self.next()[1]
            left = ("bin", op, left, self.expr(PREC[op] + 1))
        return left

    def atom(self):
        if self.toks[self.i][0] == "str":
            return ("str", self.next()[1][1:-1])
        if self.toks[self.i][0] == "num":
            return ("num", int(self.next()[1]))
        if self.peek() == "-":
            self.next()
            return ("bin", "-", ("num", 0), self.atom())
        if self.peek() == "(":
            self.next(); e = self.expr(); self.eat(")")
            return e
        n = self.name()
        if self.peek() != "(":
            return ("var", n)
        self.next()
        args = []
        while self.peek() != ")":
            args.append(self.expr())
            if self.peek() != ")":
                self.eat(",")
        self.eat(")")
        return ("call", n, args)

# ---------- Checker + code generator (stack machine) ----------
REGS = ["rdi", "rsi", "rdx", "rcx", "r8", "r9"]
CMP = {"==": "sete", "!=": "setne", "<": "setl", ">": "setg", "<=": "setle", ">=": "setge"}

class Gen:
    def __init__(self, fns):
        self.fns, self.out, self.labels, self.strings = fns, [], 0, []

    def emit(self, *lines):
        self.out += ["    " + l for l in lines]

    def label(self):
        self.labels += 1
        return f".L{self.labels}"

    def slot(self, name):
        if name not in self.vars:
            fail(f"{self.fn}: unknown variable {name!r}")
        return f"[rbp-{self.vars[name]}]"

    def expr(self, e):
        """Leaves the result in rax."""
        if e[0] == "num":
            if e[1] >= 2**63:
                fail(f"number too large: {e[1]}")
            self.emit(f"mov rax, {e[1]}")
        elif e[0] == "str":
            label = f"bb_str_{len(self.strings)}"
            data = ",".join(str(b) for b in e[1].encode() + b"\0")
            self.strings.append(f"{label}: .byte {data}")
            self.emit(f"lea rax, [rip+{label}]")
        elif e[0] == "var":
            self.emit(f"mov rax, {self.slot(e[1])}")
        elif e[0] == "call":
            _, name, args = e
            want = BUILTINS[name] if name in BUILTINS else len(self.fns[name][0]) if name in self.fns else None
            if want is None:
                fail(f"{self.fn}: unknown function {name!r}")
            if len(args) != want:
                fail(f"{self.fn}: {name} takes {want} argument(s), got {len(args)}")
            for a in args:
                self.expr(a); self.emit("push rax")
            for reg in reversed(REGS[:len(args)]):
                self.emit(f"pop {reg}")
            self.emit(f"call bb_{name}" if name in BUILTINS else f"call bb_fn_{name}")
        else:
            _, op, left, right = e
            self.expr(left); self.emit("push rax")
            self.expr(right); self.emit("mov rcx, rax", "pop rax")
            if op in CMP:
                self.emit("cmp rax, rcx", f"{CMP[op]} al", "movzx rax, al")
            elif op in "/%":
                self.emit("cqo", "idiv rcx")
                if op == "%":
                    self.emit("mov rax, rdx")
            else:
                self.emit({"+": "add", "-": "sub", "*": "imul"}[op] + " rax, rcx")

    def stmt(self, s):
        if s[0] == "let":
            self.expr(s[2])
            self.vars.setdefault(s[1], 8 * (len(self.vars) + 1))
            self.emit(f"mov {self.slot(s[1])}, rax")
        elif s[0] == "set":
            self.expr(s[2]); self.emit(f"mov {self.slot(s[1])}, rax")
        elif s[0] == "return":
            self.expr(s[1]); self.emit("leave", "ret")
        elif s[0] == "expr":
            self.expr(s[1])
        elif s[0] == "if":
            other, end = self.label(), self.label()
            self.expr(s[1]); self.emit("test rax, rax", f"jz {other}")
            for x in s[2]: self.stmt(x)
            self.emit(f"jmp {end}"); self.out.append(f"{other}:")
            for x in s[3]: self.stmt(x)
            self.out.append(f"{end}:")
        else:
            top, end = self.label(), self.label()
            self.out.append(f"{top}:")
            self.expr(s[1]); self.emit("test rax, rax", f"jz {end}")
            for x in s[2]: self.stmt(x)
            self.emit(f"jmp {top}"); self.out.append(f"{end}:")

    def function(self, name, params, body):
        self.fn, self.vars = name, {}
        outer, self.out = self.out, []
        for reg, p in zip(REGS, params):
            self.vars[p] = 8 * (len(self.vars) + 1)
            self.emit(f"mov {self.slot(p)}, {reg}")
        for s in body: self.stmt(s)
        self.emit("xor eax, eax", "leave", "ret")
        inner, self.out = self.out, outer
        self.out += [f"bb_fn_{name}:", "    push rbp", "    mov rbp, rsp",
                     f"    sub rsp, {(8 * len(self.vars) + 15) // 16 * 16}"] + inner

    def program(self):
        if "main" not in self.fns or self.fns["main"][0]:
            fail("need a 'fn main()' with no parameters")
        for name, (params, body) in self.fns.items():
            self.function(name, params, body)
        return "\n".join([".intel_syntax noprefix", ".text", ".global _start", "_start:",
                          "    mov [rip+bb_stack], rsp",
                          "    mov rax, [rsp]", "    lea rax, [rsp+rax*8+16]",
                          "    mov [rip+bb_env], rax",
                          "    call bb_fn_main", "    mov edi, eax", "    mov eax, 60",
                          "    syscall", *self.out]) + RUNTIME + "\n".join([".data", *self.strings, ""])

# print(n): convert to decimal and write it with a Linux system call (no libc)
RUNTIME = """
bb_print:
    mov rax, rdi
    mov r8, rdi
    sub rsp, 40
    lea rsi, [rsp+39]
    mov byte ptr [rsi], 10
    mov rcx, 10
    test rax, rax
    jns 1f
    neg rax
1:  xor edx, edx
    div rcx
    add dl, '0'
    dec rsi
    mov [rsi], dl
    test rax, rax
    jnz 1b
    test r8, r8
    jns 2f
    dec rsi
    mov byte ptr [rsi], '-'
2:  lea rdx, [rsp+40]
    sub rdx, rsi
    mov edi, 1
    mov eax, 1
    syscall
    add rsp, 40
    ret

# argc(): number of command-line arguments, not counting the program name
bb_argc:
    mov rax, [rip+bb_stack]
    mov rax, [rax]
    dec rax
    ret

# arg(i): argument i, starting at 0; an empty string if there is no such argument
bb_arg:
    mov rax, [rip+bb_stack]
    mov rcx, [rax]
    dec rcx
    cmp rdi, rcx
    jae 1f
    mov rax, [rax+rdi*8+16]
    ret
1:  lea rax, [rip+bb_empty]
    ret

# len(s): length of a string in bytes
bb_len:
    xor eax, eax
1:  cmp byte ptr [rdi+rax], 0
    je 2f
    inc rax
    jmp 1b
2:  ret

# at(s, i): byte i of a string (the caller keeps i within 0..len)
bb_at:
    movzx eax, byte ptr [rdi+rsi]
    ret

# putc(c): write one byte
bb_putc:
    push rdi
    mov rsi, rsp
    mov edx, 1
    mov edi, 1
    mov eax, 1
    syscall
    pop rdi
    ret

# fetch(url): download a page with curl; returns "" on failure; at most 8 MB
bb_fetch:
    push rbp
    mov rbp, rsp
    sub rsp, 112
    mov [rbp-8], rdi
    lea rdi, [rbp-16]
    mov eax, 22                 # pipe
    syscall
    mov eax, 57                 # fork
    syscall
    test rax, rax
    jnz 3f
    mov edi, [rbp-12]
    mov esi, 1
    mov eax, 33                 # dup2
    syscall
    mov edi, [rbp-16]
    mov eax, 3
    syscall
    lea rax, [rip+bb_curl]
    mov [rbp-96], rax
    lea rax, [rip+bb_flags]
    mov [rbp-88], rax
    lea rax, [rip+bb_compressed]
    mov [rbp-80], rax
    lea rax, [rip+bb_m]
    mov [rbp-72], rax
    lea rax, [rip+bb_twenty]
    mov [rbp-64], rax
    lea rax, [rip+bb_url]
    mov [rbp-56], rax
    mov rax, [rbp-8]
    mov [rbp-48], rax
    mov qword ptr [rbp-40], 0
    lea rdi, [rip+bb_curl]
    lea rsi, [rbp-96]
    mov rdx, [rip+bb_env]
    mov eax, 59                 # execve
    syscall
    mov edi, 127
    mov eax, 60
    syscall
3:  mov [rbp-24], rax
    mov edi, [rbp-12]
    mov eax, 3
    syscall
    mov qword ptr [rbp-32], 0   # bytes read so far
4:  mov edx, 8388607
    sub rdx, [rbp-32]
    jz 5f
    mov edi, [rbp-16]
    lea rsi, [rip+bb_page]
    add rsi, [rbp-32]
    xor eax, eax                # read until end of file
    syscall
    test rax, rax
    jle 5f
    add [rbp-32], rax
    jmp 4b
5:  mov rax, [rbp-32]
    lea rsi, [rip+bb_page]
    mov byte ptr [rsi+rax], 0
    mov edi, [rbp-16]
    mov eax, 3
    syscall
    mov rdi, [rbp-24]
    xor esi, esi
    xor edx, edx
    xor r10d, r10d
    mov eax, 61                 # wait4
    syscall
    lea rax, [rip+bb_page]
    leave
    ret

# alloc(n): n zeroed 8-byte cells from a fixed 32 MB arena
bb_alloc:
    mov rax, [rip+bb_used]
    lea rcx, [rax+rdi*8]
    cmp rcx, 33554432
    ja 1f
    mov [rip+bb_used], rcx
    lea rcx, [rip+bb_heap]
    add rax, rcx
    ret
1:  mov edi, 3                  # out of memory: exit status 3
    mov eax, 60
    syscall

# load(p, i) and store(p, i, v): read or write cell i (no bounds check)
bb_load:
    mov rax, [rdi+rsi*8]
    ret
bb_store:
    mov [rdi+rsi*8], rdx
    ret

# read_input(): all of standard input as a string (at most 8 MB)
bb_read_input:
    xor r8d, r8d
1:  mov edx, 8388607
    sub rdx, r8
    jz 2f
    lea rsi, [rip+bb_input]
    add rsi, r8
    xor edi, edi
    xor eax, eax
    syscall
    test rax, rax
    jle 2f
    add r8, rax
    jmp 1b
2:  lea rax, [rip+bb_input]
    mov byte ptr [rax+r8], 0
    ret

# exit(n): stop with exit status n
bb_exit:
    mov eax, 60
    syscall

# eputc(c): write one byte to standard error
bb_eputc:
    push rdi
    mov rsi, rsp
    mov edx, 1
    mov edi, 2
    mov eax, 1
    syscall
    pop rdi
    ret

# puts(s): write a string and a newline
bb_puts:
    mov rsi, rdi
    xor edx, edx
1:  cmp byte ptr [rsi+rdx], 0
    je 2f
    inc rdx
    jmp 1b
2:  mov edi, 1
    mov eax, 1
    syscall
    lea rsi, [rip+bb_newline]
    mov edx, 1
    mov eax, 1
    syscall
    ret

# check(url): run curl and return the HTTP status code (0 = no response)
bb_check:
    push rbp
    mov rbp, rsp
    sub rsp, 112
    mov [rbp-8], rdi
    lea rdi, [rbp-16]           # pipe: read end, write end
    mov eax, 22
    syscall
    mov eax, 57                 # fork
    syscall
    test rax, rax
    jnz 3f
    mov edi, [rbp-12]           # child: stdout -> pipe
    mov esi, 1
    mov eax, 33
    syscall
    lea rax, [rip+bb_curl]      # build argv
    mov [rbp-96], rax
    lea rax, [rip+bb_s]
    mov [rbp-88], rax
    lea rax, [rip+bb_o]
    mov [rbp-80], rax
    lea rax, [rip+bb_null]
    mov [rbp-72], rax
    lea rax, [rip+bb_w]
    mov [rbp-64], rax
    lea rax, [rip+bb_fmt]
    mov [rbp-56], rax
    lea rax, [rip+bb_m]
    mov [rbp-48], rax
    lea rax, [rip+bb_five]
    mov [rbp-40], rax
    lea rax, [rip+bb_url]
    mov [rbp-32], rax
    mov rax, [rbp-8]
    mov [rbp-24], rax
    mov qword ptr [rbp-16], 0
    lea rdi, [rip+bb_curl]
    lea rsi, [rbp-96]
    mov rdx, [rip+bb_env]
    mov eax, 59                 # execve
    syscall
    mov edi, 127
    mov eax, 60
    syscall
3:  mov [rbp-24], rax           # parent: save child pid
    mov edi, [rbp-12]
    mov eax, 3                  # close write end
    syscall
    mov qword ptr [rbp-40], 0
    mov qword ptr [rbp-32], 0
    mov edi, [rbp-16]
    lea rsi, [rbp-40]
    mov edx, 3
    xor eax, eax                # read the 3 digits
    syscall
    mov edi, [rbp-16]
    mov eax, 3
    syscall
    mov rdi, [rbp-24]
    xor esi, esi
    xor edx, edx
    xor r10d, r10d
    mov eax, 61                 # wait4
    syscall
    xor eax, eax
    lea rsi, [rbp-40]
4:  movzx rcx, byte ptr [rsi]
    test rcx, rcx
    jz 5f
    imul rax, rax, 10
    lea rax, [rax+rcx-48]
    inc rsi
    jmp 4b
5:  leave
    ret

.data
bb_env: .quad 0
bb_stack: .quad 0
bb_empty: .byte 0
bb_newline: .byte 10
bb_curl: .asciz "/usr/bin/curl"
bb_s: .asciz "-s"
bb_o: .asciz "-o"
bb_null: .asciz "/dev/null"
bb_w: .asciz "-w"
bb_fmt: .asciz "%{http_code}"
bb_m: .asciz "--max-time"
bb_five: .asciz "5"
bb_url: .asciz "--url"
bb_flags: .asciz "-sSfL"
bb_compressed: .asciz "--compressed"
bb_twenty: .asciz "20"

.bss
bb_page: .zero 8388608
bb_input: .zero 8388608
bb_used: .zero 8
.balign 8
bb_heap: .zero 33554432
"""

def main():
    if len(sys.argv) != 2 or not sys.argv[1].endswith(".bb"):
        sys.exit("usage: python3 bbc.py file.bb")
    path = sys.argv[1]
    out = path[:-3]
    with open(path) as f:
        asm = Gen(Parser(lex(f.read())).program()).program()
    with open(out + ".s", "w") as f:
        f.write(asm)
    subprocess.run(["as", out + ".s", "-o", out + ".o"], check=True)
    subprocess.run(["ld", out + ".o", "-o", out], check=True)
    print(f"built {out}")

if __name__ == "__main__":
    main()
