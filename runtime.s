.intel_syntax noprefix
.text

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
