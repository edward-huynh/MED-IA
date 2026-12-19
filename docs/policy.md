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

Mean SSIM computed on 8-bit luma (Rec. 601), 8x8 windows, stride 4,
`C1 = (0.01*255)^2`, `C2 = (0.03*255)^2`. For images with transparency the
alpha channel is compared with the same SSIM and the lower of the two scores is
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
3. Quantise to one global palette. Binary-search the colour count in 16..=256
   for the smallest result with mean frame SSIM >= target.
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

(empty: nothing measured yet)
