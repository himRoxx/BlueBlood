# Contributing

## Report a page that renders wrong

This is the most useful contribution. Open an issue with the URL, the command you ran, what you expected and what you got.

Check the [limitations](README.md#limitations) first: the renderer does no layout or painting.

## Change the code

Build instructions are in the [README](README.md#building-from-source). Before opening a pull request:

```sh
docker build -t blueblood .
docker run --rm blueblood hello    # prints 49
docker run --rm blueblood --show https://quotes.toscrape.com/js/
```

If you change `bbc.bb`, check that the compiler still reproduces itself:

```sh
python3 bbc.py bbc.bb && chmod +x bbc
./bbc < bbc.bb > stage2.s && as stage2.s runtime.s -o stage2.o && ld stage2.o -o stage2
./stage2 < bbc.bb > stage3.s
cmp stage2.s stage3.s && echo OK
```
