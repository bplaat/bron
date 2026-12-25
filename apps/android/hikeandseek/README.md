# Hike and Seek Scanner Android App

An Android app that turns the printed checkpoint sheet of a Hike and Seek event into a GPX file. Take a photo of the
sheet and import the checkpoints in OsmAnd, Organic Maps or your Garmin. No account, no ads, no tracking and no Google Play
Services. Only the map needs internet, photos are read on the device.

## Install the app

Download the latest `apk` file from the [releases](https://github.com/bplaat/bron/releases?q=Hike+and+Seek+Scanner&expanded=true) of this app.

<a href="https://github.com/bplaat/bron/releases?q=Hike+and+Seek+Scanner&expanded=true"><img alt="Direct apk download" src="../../../docs/images/direct-apk-download.png" width="200"></a>

## Features

- Reads the checkpoints from photos of the sheet, also when it is crooked, curled or sideways
- Warns when it is too dark, out of focus or moving, and waits for a sharp moment to take the photo
- Works with the different layouts of every year: a list, a table or cards, any number of columns and sides, and the
  coordinates before, after or below the description
- Reads RD coordinates with 3 to 6 digits or in kilometers, GPS positions in degrees, minutes or seconds, UTM and MGRS
- Repairs misread checkpoint numbers with the numbering of the sheet and marks everything that needs a check
- Finds the missing first digits of the RD coordinates with the town names on the sheet, or lets you tap the right place on
  the map
- Shows the checkpoints on an interactive OpenStreetMap, every numbering series on the sheet, such
  as `12`, `B` and `S3`, has its own color
- Edit, add and delete checkpoints, and save multiple sheets
- Share or save the checkpoints as a GPX file with colors

## How it works

The [native](native) crate contains everything that is not Android specific:

1. [ocrs](https://github.com/robertknight/ocrs) finds the sheet in the photo and reads it in five sizes. A digit that is
   not the same in all of them is marked, because a misread digit is almost never the same in every size. Descriptions are
   only read once, because recognizing text takes the most time.
2. All coordinates on a sheet are written in the same way, so the parser tries every notation and uses the one that fits
   the most. Other notations than a few RD digits only count when they are a place around the Netherlands. It then follows the direction of the text over the
   sheet to find the other texts in the same row, and splits those in the number and the description.
3. The numbering of the sheet repairs misread numbers. The checkpoints of another side are added by their number.
4. The coordinates on a sheet are mostly Rijksdriehoek coordinates without the first and last digits, such as `4422 8219` for
   `144220 382190`. The same digits repeat every 100 km, so there are only a few places in the Netherlands where a hike can
   be. The towns that are named on the sheet tell which one is right, else you tap it on the map. Complete coordinates don't need this.

The list of towns comes from the Dutch address register and is updated with:

```sh
cargo run --release -p hikeandseek-tools towns
```

## Text recognition models

The models are made by the ocrs project and licensed under
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). They are not committed, the [tools](tools) crate downloads
them to `assets`. `cargo xtask install-android` and `release-android` run it before the build, or run it yourself:

```sh
cargo run --release -p hikeandseek-tools
```

## License

Copyright © 2026 [Bastiaan van der Plaat](https://bplaat.nl/)

Licensed under the [MIT](../../../LICENSE) license.
