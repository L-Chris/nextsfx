// Run from the repository root with two built web engines. This benchmark
// never ships with the site and does not add a legacy decoder to the app.
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import assert from 'node:assert/strict'

const [baseline, wav, limit = '1024', output] = process.argv.slice(2)
const budget = Number(limit)
if (!wav || ![256, 1024, 4096].includes(budget))
  throw Error('Usage: node scripts/compare.mjs OLD_SITE WAV [256|1024|4096] [OUTPUT_DIR]')

async function load(dir) {
  const engine = await import(pathToFileURL(resolve(dir, 'engine.js')))
  engine.initSync({ module: readFileSync(resolve(dir, 'engine_bg.wasm')) })
  return engine
}
const old = await load(baseline)
const current = await load('target/site')
const reference = old.wav(readFileSync(wav))
const rounds = 500

function run(engine) {
  let patch,
    loss = Infinity
  globalThis.nextsfxProgress = (_, score, bytes) => {
    assert(Number.isFinite(score) && score <= loss + 1e-6)
    if (bytes.length) patch = bytes.slice()
    loss = score
  }
  const start = performance.now()
  engine.optimize(reference, budget, rounds)
  const fitted = performance.now()
  const pcm = engine.render(patch)
  const end = performance.now()
  assert(patch.length <= budget && pcm.length === reference.length && pcm.every(Number.isFinite))
  assert.deepEqual(engine.from_text(engine.to_text(patch)), patch)
  let energy = 0,
    error = 0
  for (let i = 0; i < pcm.length; i += 600) {
    let a = 0,
      b = 0
    for (let j = i; j < Math.min(pcm.length, i + 600); j++) {
      a += reference[j] ** 2
      b += pcm[j] ** 2
    }
    energy += a
    error += (Math.sqrt(a) - Math.sqrt(b)) ** 2
  }
  const stats = {
    bytes: patch.length,
    loss: old.compare(reference, pcm),
    envelope: energy ? Math.sqrt(error / energy) : null,
    fit_ms: fitted - start,
    render_ms: end - fitted,
  }
  return { patch, pcm, stats }
}

const before = run(old)
const after = run(current)
console.log(
  JSON.stringify({ wav, budget, rounds, before: before.stats, after: after.stats }, null, 2),
)

// Optional export for the comparison player. Only repackage compatible
// baseline results, and check their decoded audio before writing either file.
if (output) {
  const data = JSON.parse(old.to_text(before.patch))
  data.transients = []
  for (const layer of [...data.tones, ...data.noises]) layer.times = []
  const repacked = current.from_text(JSON.stringify(data))
  assert.deepEqual(current.render(repacked), before.pcm)
  mkdirSync(output, { recursive: true })
  writeFileSync(resolve(output, 'before.sfx'), repacked)
  writeFileSync(resolve(output, 'after.sfx'), after.patch)
}
