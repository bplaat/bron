# Fetch

A small library for my Android apps to fetch data, files and images from the internet on a background thread, with the
result on the main thread.

```java
FetchDataTask.with(this).load("https://example.com/data.json").withCache().then(data -> {}).fetch();
FetchFileTask.with(this).load("https://example.com/big.zip").into(file).progress((done, total) -> {}).fetch();
FetchImageTask.with(this).load("https://example.com/image.png").fadeIn().into(imageView).fetch();
```

- `FetchDataTask` loads bytes with any method, headers and body
- `FetchFileTask` downloads into a file with progress, an interrupted download continues the next time
- `FetchImageTask` loads an image into an `ImageView`, decoded smaller with `width` and kept in memory
- `withCache` stores downloads in the cache directory, `maxAge` downloads them again when they are older, but old ones
  are still used when there is no internet. The least recently used files are deleted above 64 MB.
- Every task can be cancelled, `FetchException` holds the status and body of an error response
