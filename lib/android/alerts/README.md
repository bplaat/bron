# Alerts

A small rating and update alert library for my Android apps, translated in English, Dutch and German.

```java
RatingAlert.updateAndShow(this, "https://play.google.com/store/apps/details?id=" + getPackageName());
UpdateAlert.checkAndShow(this, "https://example.com/app/version.txt", "https://example.com/app/app-%s.apk");
```

- `RatingAlert` asks to rate the app on the store page after 5 launches and 2 days, until it is rated or hidden
- `UpdateAlert` fetches a text with a newer `major.minor.patch` version and opens the update page with that version
  filled in at `%s`. It is skipped when Google Play installed the app, because Google Play updates it itself.
