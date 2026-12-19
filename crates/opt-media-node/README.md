# opt-media

Image compression for Node.js: JPEG, PNG, GIF and WebP. Keeps the input
format, never returns a larger file, and drives lossy decisions from a quality
target (SSIM) chosen by one `level` setting.

```js
const { optimize } = require('opt-media')
const fs = require('node:fs')

const input = fs.readFileSync('photo.jpg')
const out = await optimize(input, { level: 30 })
// out.data (Buffer), out.format, out.width, out.height, out.changed, out.ssim
if (out.changed) fs.writeFileSync('photo.jpg', out.data)
```

`optimize` runs on the libuv thread pool, so it does not block the event loop.
`optimizeSync` blocks the caller. `compareSync(a, b)` returns the SSIM score of
`b` against `a`.

| Option | Default | Meaning |
|---|---|---|
| `level` | 30 | 5 (gentle) to 100 (strong) |
| `losslessOnly` | false | Never change a pixel |
| `stripMetadata` | false | Drop EXIF, ICC, text chunks; EXIF rotation is applied to the pixels first |

Errors (unsupported or corrupt input, level outside 5 to 100) reject the
promise, or throw for the sync functions. Corrupt input is never returned as if
it were a valid image.

Status: early development. See the repository for the policy and what has and
has not been measured: https://github.com/edward-huynh/MED-IA

Licence: MIT OR Apache-2.0.
