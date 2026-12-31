# Alerts

A small rating and update alert library for my Android apps, translated in English, Dutch and German.

```java
RatingAlert.updateAndShow(this, "https://github.com/example/app");
UpdateAlert.checkAndShow(this, "https://example.com/app/version.txt", "https://example.com/app/app-%s.apk");
// Show the restart snackbar of a Google Play update above a view, like a bottom navigation
UpdateAlert.checkAndShow(this, bottomNavigation, "https://example.com/app/version.txt", "https://example.com/app/app-%s.apk");
```

- `RatingAlert` asks to rate the app on Google Play after 5 launches and 2 days, until it is rated or hidden. When
  Google Play didn't install the app, it asks to star its GitHub repository instead.
- `UpdateAlert` fetches a text with a newer `major.minor.patch` version and opens the update page with that version
  filled in at `%s`. When Google Play installed the app, it downloads a new release in the app instead and shows a
  snackbar to restart with it. A release with an update priority of 4 or higher must be installed before the app can
  be used.
