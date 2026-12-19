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
  await assert.rejects(optimize(fx('ui.png'), { level: 3 }), /level/)
  await assert.rejects(optimize(fx('ui.png'), { level: 500 }), /level/)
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

test('type converts and the case does not matter', async () => {
  const input = fx('ui.png')
  for (const [type, format] of [['WEBP', 'webp'], ['Jpeg', 'jpeg'], ['jpg', 'jpeg'], ['png', 'png'], ['gif', 'gif']]) {
    const out = await optimize(input, { type })
    assert.equal(out.format, format, type)
    assert.equal(out.changed, true)
  }
  await assert.rejects(optimize(input, { type: 'bmp' }), /type/)
})

test('type auto picks the smallest, never more than the input', async () => {
  const input = fx('ui.png')
  const out = await optimize(input, { type: 'auto' })
  assert.ok(out.data.length < input.length / 2)
  assert.notEqual(out.format, undefined)
})

test('explicit type can be larger than the input and says so', async () => {
  const out = await optimize(fx('photo-q75.jpg'), { type: 'png' })
  assert.equal(out.format, 'png')
  assert.equal(out.largerThanInput, true)
})

test('size accepts presets, WxH strings and objects', async () => {
  const input = fx('photo-q92.jpg') // 1024x768
  const a = await optimize(input, { size: 'hd' })
  assert.deepEqual([a.width, a.height], [960, 720])
  const b = await optimize(input, { size: '500x500' })
  assert.deepEqual([b.width, b.height], [500, 375])
  const c = await optimize(input, { size: { width: 400, height: 400 } })
  assert.deepEqual([c.width, c.height], [400, 300])
  const d = await optimize(input, { size: '4k' }) // already inside: untouched
  assert.deepEqual([d.width, d.height], [1024, 768])
  await assert.rejects(optimize(input, { size: 'huge' }), /size/)
  await assert.rejects(optimize(input, { size: { width: 0, height: 10 } }), /size/)
})

test('size and type together, with a background for JPEG', async () => {
  const out = await optimize(fx('logo-alpha.png'), { type: 'jpeg', size: '100x100', background: '#000000' })
  assert.equal(out.format, 'jpeg')
  assert.deepEqual([out.width, out.height], [100, 100])
  await assert.rejects(optimize(fx('logo-alpha.png'), { background: 'red' }), /colour/)
})

test('maxInputPixels rejects and 0 disables the check', async () => {
  const input = fx('photo-q92.jpg')
  await assert.rejects(optimize(input, { maxInputPixels: 1000 }), /limit/)
  const out = await optimize(input, { maxInputPixels: 0 })
  assert.ok(out.data.length > 0)
})
