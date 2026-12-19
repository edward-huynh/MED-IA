'use strict'
// Compare med-ia with a sharp pipeline on the same files.
// usage: node bench/vs-sharp.js [DIR] [LEVEL]
// sharp pipeline: resize to fit 3840x2160 without enlarging, WebP quality 80,
// first frame only. med-ia is run twice: keeping the format, and with the same
// output type and size as sharp ({ type: 'webp', size: '4k' }), which is the
// like-for-like row.
const fs = require('node:fs')
const path = require('node:path')
const sharp = require('sharp')
const { optimize, compareSync } = require('..')

const dir = process.argv[2] || path.join(__dirname, '..', 'test', 'fixtures')
const level = Number(process.argv[3] || 30)

async function timed(fn) {
  const t = process.hrtime.bigint()
  const r = await fn()
  return [r, Number(process.hrtime.bigint() - t) / 1e6]
}

async function main() {
  const files = fs.readdirSync(dir).filter((f) => /\.(jpe?g|png|gif|webp)$/i.test(f)).sort()
  console.log(`| file | in | keep format L${level} | ssim | webp+4k L${level} | ssim | ms | sharp webp q80 | ssim | ms |`)
  console.log('|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|')
  for (const f of files) {
    const input = fs.readFileSync(path.join(dir, f))
    const keep = await optimize(input, { level })
    const [conv, msConv] = await timed(() => optimize(input, { level, type: 'webp', size: '4k' }).catch((e) => ({ error: e.message })))
    const [theirs, msTheirs] = await timed(() =>
      sharp(input).rotate().resize(3840, 2160, { fit: 'inside', withoutEnlargement: true }).webp({ quality: 80 }).toBuffer({ resolveWithObject: true }),
    )
    const q = (out, w, h) => (out.error || w !== out.width || h !== out.height ? 'n/a' : compareSync(input, out.data).toFixed(4))
    const meta = await sharp(input).rotate().metadata()
    const convCell = conv.error ? `error: ${conv.error}` : conv.data.length
    console.log(
      `| ${f} | ${input.length} | ${keep.data.length} | ${compareSync(input, keep.data).toFixed(4)} | ${convCell} | ${conv.error ? 'n/a' : compareSync(input, conv.data).toFixed(4)} | ${msConv.toFixed(0)} | ${theirs.data.length} | ${theirs.info.width === meta.width ? compareSync(input, theirs.data).toFixed(4) : 'n/a'} | ${msTheirs.toFixed(0)} |`,
    )
  }
}
main()
