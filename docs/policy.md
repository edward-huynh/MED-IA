# Compression policy

Status: initial design. Numbers marked **[calibrate]** are starting values.
They are replaced by values measured with `opt-media-bench` and each change is
recorded in the "Calibration log" at the end of this file.

## Principles

1. **Keep the input format.** JPEG in, JPEG out. PNG in, PNG out.
2. **Lossless first.** A lossless pass always runs. A lossy pass runs only when
   it is allowed and only while it stays above the quality target.
3. **Never larger.** If the best candidate is not smaller than the input, the
   input bytes are returned and `changed = false`.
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
   SSIM >= target.
4. Encode each frame as the bounding box of what changed from the previous
   canvas, using a transparent index for unchanged pixels.
5. Pick the smaller of the result and the input.

Acceptance test: frame count <= input, total duration equal, mean SSIM >=
target.

### WebP
Lossy WebP (and any other input that is not animated) is re-encoded with
libwebp lossy, binary-searching quality in 30..=95 for SSIM >= target.
Lossless WebP and animated WebP are returned unchanged **[calibrate]**.

## Options

| Option | Default | Meaning |
|---|---|---|
| `level` | 30 | Quality target, see above |
| `lossless_only` | false | Never change a pixel |
| `strip_metadata` | false | Drop EXIF, ICC, text chunks |
| `keep_if_larger` | true | Guard from principle 3. Turning it off is for tests |

## Calibration log

### 2026-12-19, first measurement (synthetic fixtures only)

Set: `opt-media-fixtures::all(false)`, 10 files, release build, Apple silicon.
Reference tools run as black boxes with stock flags: `pngquant --quality=65-90`,
`jpegoptim --max=85`, `gifsicle -O3`. Scores in the table use *our* metric for
every tool.

| File | Tool | Saved | SSIM |
|---|---|---:|---:|
| ui.png (flat graphic) | opt-media L30 | 90.7% | 0.9835 |
| ui.png | pngquant 65-90 | 65.0% | 0.9908 |
| photo.png (noisy) | opt-media L30 | 79.3% | 0.9840 |
| photo.png | pngquant 65-90 | 81.4% | 0.9709 |
| logo-alpha.png | opt-media L30 | 90.8% | 0.9836 |
| logo-alpha.png | pngquant 65-90 | 88.3% | 0.7872 |
| photo-q92.jpg | opt-media L30 | 20.7% | 0.981 |
| photo-q92.jpg | jpegoptim max85 | 29.7% | 0.9245 |
| anim.gif | opt-media (any level) | 86.1% | 1.0000 |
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

`crates/opt-media-node/bench/vs-sharp.js`: sharp resizes to fit 3840x2160 and
writes WebP quality 80, first frame only. opt-media at level 30. Scores use our
metric where the output size matches the input.

| File | opt-media bytes / SSIM | sharp bytes / SSIM |
|---|---|---|
| photo-q92.jpg (in 199 346) | 158 154 / 0.984 | 55 216 / 0.895 |
| photo-q75.jpg (in 72 371) | 47 452 / 0.982 | 25 992 / 0.941 |
| ui.png (in 28 088) | 2 605 / 0.984 | 24 096 / 0.996 |
| logo-alpha.png (in 29 082) | 2 665 / 0.984 | 5 172 / 0.991 |
| anim.gif (in 54 106) | 7 527, 12 frames | 442, 1 frame (animation lost) |

Reading: on photographs sharp's output is 2.5 to 3 times smaller than ours,
and that comes with lower measured quality, so the two are not at the same
operating point. Part of sharp's size advantage is the format change itself
(WebP), which opt-media does not do by default. On flat graphics opt-media is
smaller. sharp takes 20 to 60 ms per file; opt-media takes 100 to 650 ms
(PNG palette search is the slow part). Whether SSIM 0.98 is the right target
is exactly what real-image review must decide.
