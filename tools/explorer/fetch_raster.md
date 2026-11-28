# explorer/fetch_raster

Fetches the raster picture (JPEG, PNG, GIF, WebP, AVIF or TIFF, at most 5 MiB) at an address by a direct,
checked read, paced per host under `pacing`.

## Arguments

- `address` (required): the picture's address.
- `pacing` (required): the name whose requests are paced together, one name for each run's reading.
- `square`: the edge of a card's square in pixels, at least 1. The picture is cut to a square from its middle,
  shrunk to at most this edge, never enlarged, and answered as JPEG. Default: the picture as served.

```
bmo use explorer/fetch_raster --json '{"address": "<image url>", "pacing": "<run name>", "square": 512}'
```

## The answer

One image block: `data`, the bytes in base64, and `mimeType`.

## Refusals

An answer with `isError: true` is a refusal and its text says why.

| Refusal | What to do |
|---|---|
| `ERROR: The square is 0; it is at least 1.` | Pass a `square` of 1 or more, or leave it out. |
| `ERROR: Not a raster image: <url>` | The address is not a picture file. Pass the image file's own address. |
| `ERROR: Image larger than 5242880 bytes: <url>` | The picture is too large. Use a smaller version of it. |
| `ERROR: HTTP <status> for <url>` | The site answered an error. Check the address, or use another picture. |
| `ERROR: The picture at <url> does not read: ...` or `The picture could not be read: ...` | The file is broken. Use another picture. |
| `ERROR: Private web address is not allowed: ...`, `Invalid web URL: ...`, `Unsupported web URL protocol: ...` | The address is refused before any request. Do not retry it. |
| `ERROR: Web request failed for <url>: ...` | The connection failed. Try once more, then use another picture. |
| `ERROR: the session names no data root: BMO_DATA_DIR is not set` | The session is set up wrong. Report it. |
