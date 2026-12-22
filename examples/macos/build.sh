#!/bin/sh
set -eu
cd "$(dirname "$0")"

for source in hello-*-x86_64.s; do
    rm -f "${source%.s}"
    nasm -f bin "$source" -o "${source%.s}"
    chmod +x "${source%.s}"
done
for source in hello*-arm64.s; do
    node build-arm64.mjs "$source"
done
for source in portable-executable/hello.s portable-executable/alert.s; do
    node portable-executable/build-portable.mjs "$source"
done
