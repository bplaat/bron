# Audio Metadata

A small library that reads the metadata of music files. It is made for scanning large libraries of
untrusted files: it seeks past the audio and the pictures, and never trusts a size in a file.

| Format             | Tags                                         | Duration                                       |
| ------------------ | -------------------------------------------- | ---------------------------------------------- |
| MP3                | ID3v2.2, ID3v2.3, ID3v2.4, APEv2 and ID3v1.1 | Xing, Info or VBRI header, otherwise as CBR    |
| M4A (AAC)          | iTunes items with freeform items             | Track header without the parts that are cut    |
| Ogg Vorbis         | Vorbis comments                              | Position of the last page                      |
| Ogg Opus           | Vorbis comments                              | Position of the last page without the pre-skip |
| WebM (Opus/Vorbis) | Matroska tags and attachments                | Info, otherwise the time of the last block     |

The format is detected from the contents of the file, other formats give `Error::Unsupported`. So do
videos. `Metadata::container` has the MIME type of the file.
Reading only: it doesn't write tags or decode audio.

## Getting started

```rust,no_run
let metadata = audio_metadata::read("song.m4a")?;
println!("{:?} by {:?}", metadata.title, metadata.artists);

if metadata.has_picture {
    for picture in audio_metadata::read_pictures("song.m4a")? {
        println!("{:?}: {}, {} bytes", picture.kind, picture.mime, picture.data.len());
    }
}
# Ok::<(), audio_metadata::Error>(())
```

`read_from` and `read_pictures_from` do the same for any `Read + Seek`. Print everything in a file
with the example:

```sh
cargo run -p audio-metadata --example audio-metadata -- song.m4a
```

## Values

- Artists, album artists, composers and genres are only separated when the file does so, with repeated
  tags or NUL separators. Text like `Tyler, The Creator` or `AC/DC` is never split. The `ARTISTS` tag
  goes before the separate values of `ARTIST`, and `artist` is always the text to display, where
  separate names are joined with a comma.
- The first usable value goes to the field of `Metadata`. All text that has no field, more values
  than its field or a value that doesn't parse is in `extra`.
- In MP3 files APEv2 only adds tags that ID3v2 doesn't have, and ID3v1 adds what is then missing.
- WebM tags of the album level go to the album fields: its `TITLE` is the album and its `ARTIST` the
  album artist. Tags without a level are about the track, and the segment title is used without a
  `TITLE` tag. Tags about chapters or other tracks are left out.
- Opus `R128_*_GAIN` values are converted to the ReplayGain reference of -18 LUFS.

## Limits

Text over 1 MiB, pictures over 64 MiB and more than 4096 tags or 16 MiB of text in a file are left
out. Encrypted ID3 frames, synchronized lyrics (`SYLT`), ratings and play counts are not read.
MP4 files with other codecs like Dolby Digital are unsupported, and QuickTime `mdta` keys are not read.
Fragmented MP4 files without a total duration in their header and chained Ogg files have no duration.
WebM files with a seek head only have the tags that it points to or that are before the audio.

## License

Copyright © 2026 [Bastiaan van der Plaat](https://github.com/bplaat)

Licensed under the [MIT](../../../LICENSE) license.
