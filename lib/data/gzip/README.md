# gzip

A small `no_std` library to compress and decompress gzip files, built on the [deflate](../deflate)
crate. It reads a single gzip member into memory and checks its CRC-32 and size. It also comes with a
small command-line tool.

## Getting started

```rs
let data = b"hello hello hello";
let compressed = gzip::compress(data);
let restored = gzip::decompress(&compressed).expect("valid gzip");
assert_eq!(restored, data);
```

`decompress` returns `None` for invalid data and for output over 1 GiB. Use `decompress_with_limit`
to set a lower limit for untrusted input:

```rs
let compressed = gzip::compress(&[0; 4096]);
assert!(gzip::decompress_with_limit(&compressed, 1024).is_none());
```

## Command line

The `gzip` binary compresses `file` to `file.gz`, or with `-d` decompresses `file.gz` back to `file`.
Like the real gzip it removes the input file afterwards and never overwrites an existing file:

```sh
cargo run -p gzip -- notes.txt
cargo run -p gzip -- -d notes.txt.gz
```

## Benchmark and fuzzing

```sh
cargo bench -p gzip
cargo xtask fuzz gzip
```

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
