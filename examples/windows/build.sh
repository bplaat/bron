#!/bin/sh
set -eu
cd "$(dirname "$0")"

for source in *.asm; do
    name=${source%.asm}
    nasm -f bin "$source" -o "$name-x86.exe"
    nasm -DWIN64 -f bin "$source" -o "$name-x64.exe"
done

for target in i686-pc-windows-gnu x86_64-pc-windows-gnu; do
    cargo run --quiet --locked -p bob -- build --release -C redsquare --target "$target"
done
