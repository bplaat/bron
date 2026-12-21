# ZIP

A small ZIP reader with an append helper and an `unzip` command. It supports stored and Deflate
entries, also with signed and unsigned data descriptors, and it checks the record bounds, entry sizes,
extra fields and CRCs. It doesn't support ZIP64, split archives and encryption.

```sh
cargo run -p zip --bin unzip -- -l archive.zip
cargo run -p zip --bin unzip -- archive.zip -d output
```

Extraction refuses to overwrite existing files. It restores modification times
from Unix or NTFS extra fields, falling back to DOS timestamps interpreted in the
local time zone. Repeated local times use the earlier occurrence. Skipped local
times leave the modification time assigned at extraction. On Unix it restores
ordinary permission bits, including executable bits, and creates relative
symlinks whose targets remain inside the destination.
Directory permissions and times are applied after their children are extracted.
Unsafe paths, escaping or cyclic symlinks, and special files are rejected. Symlink
extraction on other operating systems reports an unsupported-feature error.
Ownership, setuid/setgid/sticky bits, ACLs, and extended attributes are not restored.

The library exposes `unix_mode()`, `is_file()`, `is_dir()`, `is_symlink()`, and
`last_modified()` on entries. `append_file()` preserves existing archive entries
and metadata while appending one regular file, `append_stored_file()` does the same
without compression. Zero padding in extra fields, which aapt2 and zipalign add for
alignment, is accepted.

Interoperability fixtures and `generate.mjs`, the independent ZIP writer that
regenerates them with Node.js, live in `tests/fixtures/`. Running the Rust tests
does not require Node.js.
