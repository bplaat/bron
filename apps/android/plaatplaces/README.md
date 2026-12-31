# PlaatPlaces Android App

An offline Android app to track the countries, regions, cities and airports you have visited, with everything a
premium visited countries app sells built in for free. No account, no ads, no tracking and no network needed.

## Install the app

The easiest way to download the app is via the [Google Play Store](https://play.google.com/store/apps/details?id=nl.plaatsoft.plaatplaces).

If you don't want to use the Google Play store, you can always download the latest `apk` file from the [releases](https://github.com/bplaat/bron/releases?q=plaatplaces&expanded=true) of this app.

<a href="https://play.google.com/store/apps/details?id=nl.plaatsoft.plaatplaces"><img alt="Get it on Google Play" src="../../../docs/images/google-play-download.png" width="200"></a>
<a href="https://github.com/bplaat/bron/releases?q=plaatplaces&expanded=true"><img alt="Direct apk download" src="../../../docs/images/direct-apk-download.png" width="200"></a>

## Features

- World map and globe with your visited, lived and wishlist countries, tap a country to set its status
- Map modes for regions, cities and airports, and a timeline that colors the map by the year of your first visit
- Regions for every country, from the Dutch provinces to the four nations of the United Kingdom
- Country pages with a map, the first visit year, a note and checklists of the regions, cities and airports
- Passport with countries, territories, continents, share of the world, trips and days traveling
- Trips with dates, transport, countries and a note
- Multiple profiles, compare with another profile or with the backup of a friend
- Share an image of your map with stats, and a home screen widget
- Export and import JSON backups, Android Auto Backup is enabled as well
- In-app updates when installed from Google Play, otherwise an update alert for new GitHub releases

## Map data

The map data comes from [Natural Earth](https://www.naturalearthdata.com/) 1:10m, public domain, with the countries
from the Dutch point of view: 196 countries and 42 territories. The [tools](tools) crate downloads it and generates
the TSV files in `assets`, which are not committed. `cargo xtask install-android` and `release-android` run it before
the build, or run it yourself:

```sh
cargo run --release -p plaatplaces-tools
```

The borders are SVG path data in units of 0.01 degree (`x = lon * 100`, `y = -lat * 100`), so every path is valid SVG
for `viewBox="-18000 -9000 36000 18000"`. Shared borders are simplified once, so neighbours always fit together. The
app projects them with the Miller projection for the map and an orthographic projection for the globe.

## License

Copyright © 2026 [Bastiaan van der Plaat](https://bplaat.nl/)

Licensed under the [MIT](../../../LICENSE) license.
