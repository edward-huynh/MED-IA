# med-ia

Image compression for Node.js: JPEG, PNG, GIF and WebP. Keeps the input
format, never returns a larger file, and drives lossy decisions from a quality
target (SSIM) chosen by one `level` setting.

```js
const { optimize } = require('med-ia')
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
| `type` | keep | `'jpeg'`, `'png'`, `'webp'`, `'gif'` (case does not matter, `'jpg'` works) or `'auto'` for the smallest |
| `size` | none | Scale down to fit `'hd'` (1280x720), `'fhd'` (1920x1080), `'2k'` (2560x1440), `'4k'` (3840x2160), `'1600x900'` or `{ width, height }`. Never enlarges; orientation-free |
| `background` | `'#ffffff'` | Colour that transparency is flattened onto for JPEG output |
| `losslessOnly` | false | Never change a pixel (cannot be combined with `size`) |
| `stripMetadata` | false | Drop EXIF, ICC, text chunks; EXIF rotation is applied to the pixels first; also accepts a colour shift when a non-sRGB profile is lost |
| `maxInputPixels` | 100000000 | Refuse bigger images; `0` turns the check off |

```js
// Signage: nothing bigger than Full HD, as WebP
const out = await optimize(input, { type: 'webp', size: 'fhd' })
```

With `type` or `size` set, the result has that format and size even when it is
larger than the input: check `out.largerThanInput`. Animated GIFs can be
resized but not converted to a still format (that rejects).

Every error (unsupported or corrupt input, bad option values, an image over
`maxInputPixels`) rejects the promise, or throws for the sync functions. Corrupt input is never returned as if
it were a valid image.

Status: early development. See the repository for the policy and what has and
has not been measured: https://github.com/edward-huynh/MED-IA

Licence: MIT OR Apache-2.0.
