'use strict'
// Compare opt-media with a sharp pipeline on the same files.
// usage: node bench/vs-sharp.js [DIR] [LEVEL]
// The sharp pipeline mirrors a common server setup: resize to fit 3840x2160
// without enlarging, convert everything to WebP quality 80, first frame only.
const fs = require('node:fs')
const path = require('node:path')
const sharp = require('sharp')
const { optimize, compareSync } = require('..')

const dir = process.argv[2] || path.join(__dirname, '..', 'test', 'fixtures')
const level = Number(process.argv[3] || 30)

async function main() {
  const files = fs.readdirSync(dir).filter((f) => /\.(jpe?g|png|gif|webp)$/i.test(f)).sort()
  console.log(`| file | in | opt-media L${level} | ms | ssim | sharp webp q80 | ms | ssim | size of sharp output |`)
  console.log('|---|---:|---:|---:|---:|---:|---:|---:|---|')
  for (const f of files) {
    const input = fs.readFileSync(path.join(dir, f))
    let t = process.hrtime.bigint()
    const mine = await optimize(input, { level })
    const msMine = Number(process.hrtime.bigint() - t) / 1e6
    const qMine = compareSync(input, mine.data)

    t = process.hrtime.bigint()
    const theirs = await sharp(input).rotate().resize(3840, 2160, { fit: 'inside', withoutEnlargement: true }).webp({ quality: 80 }).toBuffer({ resolveWithObject: true })
    const msTheirs = Number(process.hrtime.bigint() - t) / 1e6
    const meta = await sharp(input).rotate().metadata()
    const same = theirs.info.width === mine.width && theirs.info.height === mine.height
    const qTheirs = same ? compareSync(input, theirs.data).toFixed(4) : 'n/a'
    console.log(`| ${f} | ${input.length} | ${mine.data.length} | ${msMine.toFixed(0)} | ${qMine.toFixed(4)} | ${theirs.data.length} | ${msTheirs.toFixed(0)} | ${qTheirs} | ${theirs.info.width}x${theirs.info.height} |`)
  }
}
main()
