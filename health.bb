fn report(url: str) {
    puts(url)
    let code = check(url)
    print(code)
    if code >= 200 {
        if code < 400 {
            puts("UP")
            return 0
        }
    }
    puts("DOWN")
    return 1
}

fn main() {
    if argc() == 0 {
        puts("usage: ./health URL...")
        return 2
    }
    let i = 0
    let failed = 0
    while i < argc() {
        if report(arg(i)) == 1 {
            failed = 1
        }
        i = i + 1
    }
    return failed
}
