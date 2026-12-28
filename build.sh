#!/bin/sh
# usage: ./build.sh name   (compiles name.bb)
./bbc < "$1.bb" > "$1.s" && as "$1.s" runtime.s -o "$1.o" && ld "$1.o" -o "$1"
