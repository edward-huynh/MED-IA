'use strict'
const test = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const { optimize, optimizeSync, compareSync } = require('..')

const fx = (name) => fs.readFileSync(path.join(__dirname, 'fixtures', name))

test('optimize resolves, keeps the format and never grows the file', async () => {
  const cases = [
    ['photo-q92.jpg', 'jpeg'],
    ['ui.png', 'png'],
    ['logo-alpha.png', 'png'],
    ['anim.gif', 'gif'],
    ['photo-q80.webp', 'webp'],
  ]
  for (const [name, format] of cases) {
    const input = fx(name)
    const out = await optimize(input, { level: 60 })
    assert.equal(out.format, format, name)
    assert.ok(Buffer.isBuffer(out.data), name)
    assert.ok(out.data.length <= input.length, `${name} grew`)
    assert.ok(out.width > 0 && out.height > 0)
    if (!out.changed) assert.deepEqual(out.data, input)
  }
})

test('a real saving is reported with a quality score', async () => {
  const input = fx('photo-q92.jpg')
  const out = await optimize(input, { level: 30 })
  assert.equal(out.changed, true)
  assert.ok(out.data.length < input.length)
  assert.ok(out.ssim >= 0.98 && out.ssim <= 1, `ssim ${out.ssim}`)
  const measured = compareSync(input, out.data)
  assert.ok(Math.abs(measured - out.ssim) < 0.01, `${measured} vs ${out.ssim}`)
})

test('higher level gives a smaller file', async () => {
  const input = fx('photo-q92.jpg')
  const gentle = await optimize(input, { level: 5 })
  const strong = await optimize(input, { level: 100 })
  assert.ok(strong.data.length < gentle.data.length)
})

test('losslessOnly keeps pixels: ssim is exactly 1', async () => {
  const out = await optimize(fx('photo-q92.jpg'), { level: 100, losslessOnly: true })
  assert.equal(out.ssim, 1)
  assert.equal(compareSync(fx('photo-q92.jpg'), out.data), 1)
})

test('stripMetadata applies the EXIF rotation to the pixels', async () => {
  const input = fx('portrait-exif6.jpg')
  const out = await optimize(input, { stripMetadata: true })
  assert.equal(out.width, 320)
  assert.equal(out.height, 240)
  assert.ok(!out.data.includes(Buffer.from('Exif')))
})

test('optimizeSync matches optimize', async () => {
  const input = fx('ui.png')
  const a = optimizeSync(input, { level: 40 })
  const b = await optimize(input, { level: 40 })
  assert.deepEqual(a.data, b.data)
})

test('bad input and bad options reject with a message', async () => {
  await assert.rejects(optimize(Buffer.from('not an image'), {}), /unsupported|decode/i)
  assert.throws(() => optimize(fx('ui.png'), { level: 3 }), /level/)
  assert.throws(() => optimize(fx('ui.png'), { level: 500 }), /level/)
  assert.throws(() => optimizeSync(fx('ui.png'), { level: 0 }), /level/)
})

test('many calls run concurrently without blocking the event loop', async () => {
  const input = fx('photo-q92.jpg')
  let ticks = 0
  const timer = setInterval(() => ticks++, 5)
  const results = await Promise.all(Array.from({ length: 8 }, () => optimize(input, { level: 60 })))
  clearInterval(timer)
  assert.equal(results.length, 8)
  assert.ok(results.every((r) => r.data.equals(results[0].data)))
  assert.ok(ticks > 0, 'event loop was blocked')
})
