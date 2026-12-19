# Compression policy

Status: initial design. Numbers marked **[calibrate]** are starting values.
They are replaced by values measured with `med-ia-bench` and each change is
recorded in the "Calibration log" at the end of this file.

## Principles

1. **Keep the input format by default.** JPEG in, JPEG out. PNG in, PNG out.
   A different format is only produced when the caller asks for it (`target`).
2. **Lossless first.** A lossless pass always runs. A lossy pass runs only when
   it is allowed and only while it stays above the quality target.
3. **Never larger by default.** If the best candidate is not smaller than the
   input, the input bytes are returned and `changed = false`. This applies when
   format and size are kept, and to `auto`. When a format or size is requested
   explicitly, the caller gets what they asked for even if it is larger, and
   `larger_than_input` says so.
4. **One control.** `Level` (5..=100) is the only quality knob. Higher is
   stronger compression.
5. **Animation is kept.** Frame count may shrink, total duration may not.
6. **Pixels are never silently wrong.** Orientation is respected, and an image
   with a colour profile is not re-encoded lossy when that would drop the
   profile.

## Quality metric

Mean SSIM with 8x8 windows, stride 4, `C1 = (0.01*255)^2`,
`C2 = (0.03*255)^2`, on 8-bit planes. The score is `0.8 * luma + 0.2 * chroma`,
where chroma is the mean of the Cb and Cr plane scores (Rec. 601). Luma alone
let a 16-colour palette pass at 0.998 while shifting colours, which matters for
brand colours, so chroma is part of the score. For images with transparency the
alpha plane is compared with the same SSIM and the lower of the two scores is
used. The reference is always the *decoded input*, not some earlier ideal.

## Level to quality target

`target_ssim(level)` is the minimum SSIM a lossy result must reach. It is a
piecewise linear curve through these anchors **[calibrate]**:

| Level | Target SSIM |
|---|---|
| 5 | 0.995 |
| 30 | 0.980 |
| 60 | 0.955 |
| 100 | 0.900 |

Default level is 30. A codec picks the strongest setting that still meets the
target. It does so by search, not by a lookup table, so the result adapts to
the image.

## Per format

### JPEG
1. Lossless candidate: rewrite the entropy coding with optimised Huffman tables.
   Pixels are identical. Metadata is kept unless `strip_metadata` is set.
2. Lossy candidate (skipped if `lossless_only`, or if the file carries an ICC
   profile and `strip_metadata` is false): decode with orientation applied,
   binary-search JPEG quality in 30..=95 for the smallest output with
   SSIM >= target, encode with optimised Huffman tables. Metadata is dropped,
   which is safe because orientation was applied to the pixels.
3. Pick the smallest candidate that meets its requirement.

Acceptance test: the lossless candidate decodes to the same pixels as the
input. The lossy candidate has SSIM >= target.

Baking an EXIF rotation into the pixels (`strip_metadata`) rearranges DCT
blocks without re-quantising. It can differ from rotating the decoded pixels
by IDCT rounding, so that one case is accepted at SSIM >= 0.9995.

### PNG
1. Lossless candidate: `oxipng` on the original bytes. Pixels identical.
2. Lossy candidate (skipped if `lossless_only` or if an `iCCP` chunk is
   present): reduce to a palette. Binary-search the colour count in 16..=256
   for the smallest result with SSIM >= target, then run `oxipng`.
3. Pick the smallest.

Acceptance test: lossless candidate decodes to identical RGBA. Lossy
candidate has SSIM >= target.

### GIF (static and animated)
1. Decode and composite every frame to a full canvas, honouring disposal.
2. Merge a frame into the previous kept frame when it is nearly identical
   (SSIM to the previous canvas >= `1 - (1 - target) / 4`). The delay of the
   merged frame is added to the kept frame. Total duration is unchanged.
   Only active from level 40 up **[calibrate]**.
3. If the frames use at most 255 distinct colours, keep them exactly (no
   loss). Otherwise quantise to one global palette and binary-search the colour
   count over 8, 16, 32, 64, 128, 255 for the smallest result with mean frame
   SSIM >= target and passing the palette banding guard.
4. Encode each frame as the bounding box of what changed from the previous
   canvas, using a transparent index for unchanged pixels.
5. Pick the smaller of the result and the input.

Acceptance test: frame count <= input, total duration equal, mean SSIM >=
target.

### WebP
Lossy WebP (and any other input that is not animated) is re-encoded with
libwebp lossy, binary-searching quality in 30..=95 for SSIM >= target.
Lossless WebP and animated WebP are returned unchanged **[calibrate]**.

## Palette banding guard

Whole-image SSIM is a mean, and a palette (PNG, GIF) can break a smooth
gradient into patches of another hue while the mean stays above target. On real
files this happened: a dark skin-tone photo turned grey-green and an orange
gradient turned into purple and pink bands, both at mean SSIM 0.98.

So palette candidates are also checked per 64x64 block. The block colour error
is the mean absolute difference of the Cb and Cr planes (0 to 255 scale); a
palette is rejected when its worst block exceeds
`1.5 + level / 50` (2.1 at level 30, 2.7 at 60, 3.5 at 100). A rejected colour
count counts as failing the target, so the search moves to more colours, and
the lossless result is the fallback. A caller that must get a result (GIF
output on request) is not refused over it. JPEG and WebP are not checked this
way: they showed no such failure, and their worst-block colour error is
dominated by ordinary chroma subsampling at edges (up to about 5 on files that
looked fine).

`med_ia::compare_detailed` reports the mean, the 5th percentile and minimum of
block SSIM, and the colour error statistics, for anyone who wants to look.
`optimize` still targets the mean only.

## Output type (`target`)

`Keep` (default), a format (`jpeg`, `png`, `webp`, `gif`; case-insensitive,
`jpg` is accepted), or `auto`.

- Pixels are decoded (orientation applied), optionally resized, then encoded by
  the target format's encoder under the same quality target as above. For an
  explicit format a result is always produced: when no lossy setting reaches
  the target, the encoder's best setting is used, or a lossless result where the
  format has one (PNG, WebP).
- **JPEG output** has no alpha. Transparency is flattened onto `background`
  (default white) before encoding, and quality is measured against the
  flattened image.
- **GIF output** keeps 1-bit transparency only (alpha >= 128 is opaque).
- **PNG and WebP** keep alpha. Each is a lossless candidate plus, unless
  `lossless_only`, a lossy or palette one found by search; the smaller wins.
- **Animated input** (several-frame GIF, APNG, animated WebP) cannot be
  converted to another format: that is an error. It can stay in its own format;
  an animated GIF can also be resized, an APNG or animated WebP cannot.
- **`auto`** tries every sensible candidate and returns the smallest, the input
  included, so it never returns more than the input unless a size was requested.
  Candidates: the input format's own optimiser (when the size is unchanged),
  lossy/lossless WebP, PNG (not offered for a JPEG source: always larger), JPEG
  (only when there is no transparency), and GIF for a GIF source. It costs more
  CPU than a fixed type. Animated images are only optimised in place.
- Any re-encode (conversion or resize) drops metadata. EXIF orientation is
  applied to the pixels first.

## Size (`max_size`)

A bounding box: `hd` 1280x720, `fhd` 1920x1080, `2k` 2560x1440 (QHD, not the
2048-pixel cinema 2K), `4k` 3840x2160, or `WIDTHxHEIGHT`.

- The image is scaled down, keeping its aspect ratio, until it fits. It is never
  enlarged, and an image that already fits is not resized at all.
- The box ignores orientation: its long side is compared with the image's long
  side and its short side with the short side. So 2160x3840 into `fhd` becomes
  1080x1920, not 1215x2160.
- EXIF orientation is applied before the box is evaluated.
- Scaling uses Lanczos3 on alpha-weighted colours so transparent edges get no
  halos.
- The quality target is measured against the *resized* image. Resizing is the
  caller's explicit decision, not a quality loss.
- The lossless JPEG path (Huffman only) is not available after a resize: pixels
  have changed.
- An animated GIF is resized frame by frame. Frame count may still shrink but
  total duration is unchanged.

## Colour profiles

Re-encoding drops an embedded ICC profile. That changes nothing visible for
sRGB and shifts colours for anything else (Display P3, Adobe RGB). The check is
structural, not by name: a profile counts as sRGB when it is an RGB profile
whose red, green and blue colorants match sRGB's (within 0.003) and whose tone
curves give 0.19 to 0.24 when evaluated at 0.5 (sRGB gives 0.214 and a pure 2.2
gamma 0.218; gamma 2.0 and 2.4 fall outside). Many tools write compact sRGB profiles that
never contain the word "sRGB", so name matching was tried first and was wrong.
Anything unparsable, wide-gamut, linear or with other curves is not sRGB.

- Same format and size kept: lossy re-encoding is skipped only for a non-sRGB
  profile (the lossless path still runs and keeps the profile).
- Conversion or resize: a non-sRGB profile makes `optimize` fail with a
  colour-profile error unless `strip_metadata` is set, which is the caller's
  consent to the shift. `auto` quietly skips conversions in that situation and
  keeps the input format.
- An sRGB profile is dropped on re-encode; sRGB is what readers assume anyway.

## Limits

`max_input_pixels` (default 50 million; for a GIF, pixels summed over frames)
makes `optimize` refuse oversized inputs before decoding them, so a hostile or
accidental huge image cannot exhaust memory. `lossless_only` cannot be combined
with a size, nor with conversion to JPEG or GIF (both change pixels).

**Memory.** Measured peak resident memory of the CLI on macOS arm64, one image:

| Input | Default | `--type auto` |
|---|---:|---:|
| 30 MP JPEG | 0.52 GB | 0.83 GB |
| 81 MP PNG | 1.49 GB | 1.79 GB |

That is about 17 to 18 bytes per pixel, or 22 bytes with `auto`. A 50-megapixel
image therefore needs roughly 1 GB, and at the old 100-megapixel default one
hostile image could need over 2 GB, times the number of images in flight.

The CLI shares a pixel budget between its workers (`--max-parallel-pixels`,
default 200 million, about 3.6 GB at the rate above; 0 turns it off). An image
waits until enough budget is free, and one image larger than the whole budget
runs alone. Six 36-megapixel PNGs on 10 cores: 3.0 GB peak without the budget,
2.8 GB with the default, 0.9 GB with a 40-million budget (one at a time).
Wall time went 32 s, 52 s and 152 s, so the budget trades speed for a bounded
footprint.

The Node package has no such budget. Work runs on libuv's thread pool, 4
threads by default (`UV_THREADPOOL_SIZE`), so at most that many images are in
flight; size the container for `threads x 18 bytes x pixels`, or lower
`maxInputPixels`. `med_ia::dimensions` reads a header cheaply for callers that
want to budget themselves.

## Options

| Option | Default | Meaning |
|---|---|---|
| `level` | 30 | Quality target, see above |
| `lossless_only` | false | Never change a pixel |
| `strip_metadata` | false | Drop EXIF, ICC, text chunks; consent to a colour-profile shift |
| `keep_if_larger` | true | Guard from principle 3. Turning it off is for tests |
| `target` | keep | Output format, see above |
| `max_size` | none | Bounding box, see above |
| `background` | `#ffffff` | Flatten colour for JPEG output |
| `max_input_pixels` | 100 000 000 | Refuse larger inputs |

## Calibration log

### 2026-12-19, first measurement (synthetic fixtures only)

Set: `med-ia-fixtures::all(false)`, 10 files, release build, Apple silicon.
Reference tools run as black boxes with stock flags: `pngquant --quality=65-90`,
`jpegoptim --max=85`, `gifsicle -O3`. Scores in the table use *our* metric for
every tool.

| File | Tool | Saved | SSIM |
|---|---|---:|---:|
| ui.png (flat graphic) | med-ia L30 | 90.7% | 0.9835 |
| ui.png | pngquant 65-90 | 65.0% | 0.9908 |
| photo.png (noisy) | med-ia L30 | 79.3% | 0.9840 |
| photo.png | pngquant 65-90 | 81.4% | 0.9709 |
| logo-alpha.png | med-ia L30 | 90.8% | 0.9836 |
| logo-alpha.png | pngquant 65-90 | 88.3% | 0.7872 |
| photo-q92.jpg | med-ia L30 | 20.7% | 0.981 |
| photo-q92.jpg | jpegoptim max85 | 29.7% | 0.9245 |
| anim.gif | med-ia (any level) | 86.1% | 1.0000 |
| anim.gif | gifsicle -O3 | 88.1% | 1.0000 |

Findings:

- Anchors in the level table are unchanged. The first run only shows that the
  search reaches each target and that results move with the level. It does not
  prove that SSIM 0.98 looks right on real signage content.
- Dropping the colour floor from 16 to 4 made PNG results depend on the level
  for flat graphics, as intended.
- GIF: this fixture has fewer than 255 colours, so it is re-encoded without
  loss and no level changes the result. Frame merging (level >= 40) did not
  trigger because every frame differs. It is untested on real content.
- gifsicle -O3 is 12% smaller than ours on the animated fixture. The gap is
  not investigated.
- The fixtures are synthetic. **Not measured:** real photographs, real
  screenshots, 4K images, large animated GIFs, visual review by a person.
  Calibration is not done until that data exists.

### 2026-12-19, versus a sharp WebP pipeline (synthetic fixtures)

`crates/med-ia-node/bench/vs-sharp.js`: sharp resizes to fit 3840x2160 and
writes WebP quality 80, first frame only. med-ia at level 30. Scores use our
metric where the output size matches the input.

| File | med-ia bytes / SSIM | sharp bytes / SSIM |
|---|---|---|
| photo-q92.jpg (in 199 346) | 158 154 / 0.984 | 55 216 / 0.895 |
| photo-q75.jpg (in 72 371) | 47 452 / 0.982 | 25 992 / 0.941 |
| ui.png (in 28 088) | 2 605 / 0.984 | 24 096 / 0.996 |
| logo-alpha.png (in 29 082) | 2 665 / 0.984 | 5 172 / 0.991 |
| anim.gif (in 54 106) | 7 527, 12 frames | 442, 1 frame (animation lost) |

Reading: on photographs sharp's output is 2.5 to 3 times smaller than ours,
and that comes with lower measured quality, so the two are not at the same
operating point. Part of sharp's size advantage is the format change itself
(WebP), which med-ia does not do by default. On flat graphics med-ia is
smaller. sharp takes 20 to 60 ms per file; med-ia takes 100 to 650 ms
(PNG palette search is the slow part). Whether SSIM 0.98 is the right target
is exactly what real-image review must decide.

### 2026-12-19, conversion and resize, like-for-like with sharp

`bench/vs-sharp.js` now runs med-ia with `{ type: 'webp', size: '4k' }`, the
same output type and box as the sharp pipeline. Level 30, synthetic fixtures.

| File | in | med-ia webp (SSIM) | sharp webp q80 (SSIM) |
|---|---:|---:|---:|
| photo-q92.jpg | 199 346 | 200 700 (0.981) | 55 216 (0.895) |
| photo-q75.jpg | 72 371 | 72 074 (0.980) | 25 992 (0.941) |
| ui.png | 28 088 | 2 968 (1.000) | 24 096 (0.996) |
| logo-alpha.png | 29 082 | 3 776 (1.000) | 5 172 (0.991) |
| ui-q90.webp | 28 722 | 19 354 (0.993) | 24 520 (0.997) |

Findings:

- On the two synthetic photographs, lossy WebP never reached SSIM 0.98 even at
  quality 95, so the search fell back to the lossless candidate. The fixtures
  are smooth fields plus per-pixel noise, which is the worst case for lossy
  coding, so this says little about real photographs. It does show the policy
  working as written: lossy only when the target is met.
- On flat graphics and transparent logos, med-ia's WebP is 2 to 8 times smaller
  than sharp's, and lossless.
- sharp is 5 to 20 times faster (65 to 130 ms against 150 to 1300 ms) because
  it makes one encode where we search.
- Animated GIF to WebP is refused (animation would be lost), while sharp
  silently returns the first frame.
- Still not measured: real photographs, 4K inputs, visual review.

### 2026-12-19, 24 real images (a personal wallpaper folder, not committed)

Eighteen JPEG, five PNG, one WebP, mostly 1920x1080, one 30-megapixel photo;
11.19 MB in total. Run with `med-ia --json --dry-run`, so nothing was written.

| Mode | Output | Saved | Lowest SSIM | Time (24 files, all cores) |
|---|---:|---:|---:|---:|
| level 5 | 8.78 MB | 21.6% | 0.995 | 5 s |
| level 30 (default) | 5.00 MB (5.66 MB after the palette guard) | 55.3% (49.4%) | 0.980 | 5 s |
| level 60 | 3.45 MB | 69.2% | 0.955 | 5 s |
| level 100 | 2.82 MB | 74.8% | 0.906 | 5 s |
| level 30, `lossless_only` | 10.69 MB | 4.5% | 1.000 | 1 s |
| level 30, type `auto` | 3.24 MB | 71.0% | 0.980 | 26 s |
| level 30, type `webp` | 3.43 MB | 69.4% | 0.980 | 22 s |
| level 30, type `webp`, size `fhd` | 3.18 MB | 71.5% | 0.980 | 6 s |

`auto` chose WebP for 19 files, JPEG for 4 and PNG for 1.

**A bug this run found, now fixed:** six JPEGs came back unchanged (0% saved)
while stock `jpegoptim` saved 53 to 85% on the same files. All six carried a
small ICC profile. The same-format path refused lossy re-encoding for any ICC
profile, and the "is it sRGB" test looked for the word "sRGB", which these
compact profiles (456 and 536 bytes, written by common tools) do not contain,
even though their colorants are exactly sRGB's. The check now reads the
colorants and curves. After the fix those files saved 17 to 91% at SSIM about
0.98. The synthetic fixtures had no such profile, which is why 63 passing tests
missed it.

Visual check by the author of this code (not by the people who will watch the
displays), one image, vector-style art with smooth gradients, the file that
shrank 91% (673 KB to 58 KB at level 30). At full-image preview size the result
is indistinguishable from the original. At 2x zoom on the sky gradient:

- level 30 (SSIM 0.98): cloud edges are a little softer and faint horizontal
  banding shows in the lower part of the gradient. Acceptable, but visible when
  looking for it.
- level 60 (target 0.955): edges are visibly smeared and banding is clearer.
- level 100 gives the same file as level 60 on this image: JPEG quality is
  searched down to a floor of 30, and that floor already satisfies both targets.
  The level scale is therefore flat above 60 for this kind of image.

Reading: a mean SSIM of 0.98 averages over the whole frame, so clean flat
regions with a few sharp edges can lose local detail while the mean stays high.
An option worth testing is a stricter local statistic (for example the 5th
percentile of window scores) next to the mean. It has not been tried, and no one
has judged it against real viewers.

Still not measured: PNG photographs at 4K, screenshots, animated GIFs from real
content, review by the people who will watch the displays.

### 2026-12-19, hostile and unusual inputs

`crates/med-ia/tests/robustness.rs`:

- About 2 200 truncated and byte-corrupted samples of every format run in the
  normal test suite, across six option sets (keep, auto, WebP plus resize, strip
  metadata at level 100, GIF output, lossless only). A longer campaign,
  `MED_IA_FUZZ_ROUNDS=60`, ran roughly 90 000 samples in about a minute. No
  panic, no call over 20 s, and every Ok result decoded to the dimensions it
  reported. The fixtures are 48x32 pixels, so this exercises parsing and
  control flow, not large-image behaviour.
- Valid but unusual inputs all worked: greyscale, grey+alpha, 16-bit RGB and
  RGBA PNG; indexed PNG with transparency; progressive, greyscale, 4:4:4, 4:1:1
  and 4:4:0 JPEG; lossless and lossy WebP with alpha; GIF with transparency
  under all four disposal modes; 1x1, 1xN and Nx1 images; extreme aspect ratios.
- A PNG header claiming 60000x60000 pixels is refused in well under a second,
  and a 100-frame GIF is refused by the pixel limit before frames pile up.
- Not covered: CMYK JPEG (could not generate one), fuzzing guided by coverage
  (this is random mutation, not libFuzzer), very large mutated images.

The Node binding and the CLI also catch panics and report them as errors, as a
second line of defence.

### 2026-12-19, local statistics on the 24 real images

New: block statistics (`med_ia::compare_detailed`, `med-ia-bench --detail`).
At level 30 every file has mean SSIM about 0.98, but the 5th percentile of
64x64 block SSIM ranges from 0.918 to 0.984 and the worst block from 0.849 to
0.972. The mean therefore does not give even quality across images. Whether a
percentile target would track what viewers see has not been tested, so it was
not adopted.

What the statistics did find, confirmed by eye at 3x zoom:

- Two PNGs (`Poster` and a 1024x1536 portrait) came out visibly damaged at
  level 30 although their mean SSIM was 0.98: hue shifted to grey-green on a
  dark face, and a smooth orange gradient split into purple and pink bands.
  Their worst-block colour error was 4.4 and 12.4. The other three PNGs scored
  1.9 or less. The palette banding guard above was added from this.
- After the guard those two files are no longer palette-reduced to 16-ish
  colours. One became lossless (1.08 MB to 0.96 MB), the other uses a larger
  palette (1.41 MB to 1.02 MB). The portrait now matches the original. The
  other still shows a faint grey cast on the nose at 3x zoom, which the guard
  does not catch (its block error is under the limit).
- Cost: level 30 over the 24 files went from 5.00 MB (55.3% saved) to 5.66 MB
  (49.4%); level 60 from 3.45 MB (69.2%) to 4.60 MB (58.9%). All of it comes
  from those two PNGs.
- The limit rests on five PNGs. Treat its constants as provisional.

### 2026-12-19, med-ia against sharp on the 24 real images

`bench/vs-sharp.js`, level 30, measured before the palette guard (the guard
does not affect WebP, so the WebP columns stand; the keep-format column is now
5.66 MB). sharp: resize to fit 3840x2160, WebP quality 80.

| | Total | Mean SSIM (23 files of equal size) | Time (24 files, one after another) |
|---|---:|---:|---:|
| input | 11.19 MB | | |
| med-ia, same format | 5.00 MB | 0.9837 | |
| med-ia, `{type:'webp', size:'4k'}` | 3.33 MB | 0.9841 | 41.8 s |
| sharp, WebP q80 | 2.67 MB | 0.9764 | 3.3 s |

Reading:

- sharp's files are 20% smaller in total and measurably lower quality (mean
  SSIM 0.976 against 0.984, and 0.92 to 0.95 on some graphics). They are not at
  the same operating point, so the size gap is not a defect of either.
- sharp wins on 15 of the 24 files on size alone. med-ia wins mostly where
  sharp's fixed quality 80 is visibly lossy (flat graphics, posters).
- med-ia is about 12 times slower. The time goes into the quality search: about
  seven lossy WebP encodes per image (roughly 0.25 s each at 1080p). Decoding
  with libwebp instead of the generic decoder made no difference (tried and
  reverted). A smarter search (interpolating SSIM against quality instead of
  bisecting) could cut the encodes to three or four. Not done.
- One 30-megapixel photo was resized to 3840x2560 by both; the SSIM column is
  not comparable there because the size changed.

### 2026-12-19, against the Clop app (black box) on the 24 real images

Clop 's own command line (`ClopCLI optimise`, the copy bundled in the installed
app) was run on copies of the files, once with default settings and once with
`--aggressive`. Only its output files were examined; no source or binary
internals were read, as `docs/provenance.md` requires. Every score below, for
every tool, is computed by this project's metric, which med-ia optimises
directly, so it favours med-ia somewhat. `med-ia-bench --against` produced the
table.

| Mode | Output | Saved | Mean SSIM | Block p5 |
|---|---:|---:|---:|---:|
| Clop, default | 8.54 MB | 23.7% | 0.9967 | 0.9916 |
| Clop, `--aggressive` | 4.19 MB | 62.6% | 0.9773 | 0.9423 |
| med-ia level 30 | 5.66 MB | 49.5% | 0.9853 | 0.9634 |
| med-ia level 60 | 4.60 MB | 58.9% | 0.9728 | 0.9390 |

By format (same runs):

| | JPEG, 18 files, 6.04 MB | PNG, 5 files, 5.13 MB |
|---|---|---|
| Clop default | 43.9% saved, SSIM 0.9955 | 0.0%, unchanged |
| Clop aggressive | 65.5%, SSIM 0.9765, p5 0.9385 | 59.4%, SSIM 0.9758, p5 0.9441 |
| med-ia level 30 | 55.9%, SSIM 0.9837, p5 0.9593 | 41.9%, SSIM 0.9892, p5 0.9754 |
| med-ia level 60 | 70.0%, SSIM 0.9699, p5 0.9331 | 46.0%, SSIM 0.9791, p5 0.9525 |

Reading:

- **Clop's default mode barely touches these files**: 18 of 24 came back
  byte-identical, including every PNG. It is a conservative mode, not
  comparable to med-ia's default. The fair pairing is `--aggressive`.
- **JPEG**: Clop aggressive and med-ia are close. Interpolating med-ia between
  levels 30 and 60 to the same mean SSIM (0.9765) gives about 63% saved against
  Clop's 65.5%, so Clop is about two points better on size, while med-ia's
  block-level worst-case scores are slightly higher (about 0.947 against 0.9385).
  Within what this one set and this metric can show, it is a tie.
- **PNG**: Clop aggressive saves much more (59% against 42%) by reducing to a
  palette, and it shows. At 3x zoom its output turns a dark face grey-green with
  speckle and breaks an orange gradient into dithered patches (worst block colour
  error 4.1 and 4.5; the same two files that led to the palette banding guard).
  med-ia keeps those two clean (one lossless, one with a faint grey cast) and
  pays for it in size. Which trade-off a display wall wants is a judgement call;
  the numbers only show where the cost lands.
- Not compared: speed, video, PDF, Clop's other modes (`--adaptive-optimisation`,
  downscale, convert), and anything about files from a different source than
  this one folder.
