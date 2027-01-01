// Offline evaluation. Feed both sets of decoded patches to BOTH loss functions.
// Run after building the current site and the reference revision's site.
import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { pathToFileURL } from 'node:url'

const [reference, ...only] = process.argv.slice(2)
if (!reference) throw Error('Usage: node tests/matching.mjs <reference site> [sample IDs...]')
const sites = [reference, 'target/site']
const [before, after] = await Promise.all(
  sites.map(async (site) => {
    const api = await import(pathToFileURL(path.resolve(site, 'engine.js')))
    await api.default({ module_or_path: fs.readFileSync(path.join(site, 'engine_bg.wasm')) })
    return api
  }),
)
function solve(engine, x) {
  let best
  globalThis.resfxProgress = (_, loss, bytes) => {
    assert(Number.isFinite(loss))
    if (bytes.length) best = bytes.slice()
  }
  engine.optimize(x, 1024, 500)
  assert(best.length >= 16 && best.length <= 1024)
  return best
}
const level = (x) => 10 * Math.log10(x.reduce((s, v) => s + v * v, 0) / x.length)
const gallery = JSON.parse(fs.readFileSync('samples/patches/index.json'))
const extra = ['river', 'rainfall', 'hail', 'rumble', 'canopy', 'simmer', 'gust_end', 'ocean']
const cases = [...gallery, ...extra.map((id) => 'archmage/' + id)]
console.log(
  'id,bytes_before,bytes_after,reference_before,reference_after,current_before,current_after,reference_change_pct,current_change_pct,tones,noises,transients,rms_delta_before_db,rms_delta_after_db',
)
for (const id of only.length ? only : cases) {
  assert(cases.includes(id), 'Unknown sample ID')
  const x = after.wav(fs.readFileSync('samples/' + id + '.wav'))
  const a = solve(before, x)
  const b = solve(after, x)
  const y = before.render(a)
  const z = after.render(b)
  assert.equal(x.length, y.length)
  assert.equal(x.length, z.length)
  const p = JSON.parse(after.to_text(b))
  const scores = [
    before.compare(x, y),
    before.compare(x, z),
    after.compare(x, y),
    after.compare(x, z),
  ]
  const [ra, rb, ca, cb] = scores
  console.log(
    [
      id,
      a.length,
      b.length,
      ...scores.map((v) => v.toFixed(4)),
      (100 * (rb / ra - 1)).toFixed(1),
      (100 * (cb / ca - 1)).toFixed(1),
      p.tones.length,
      p.noises.length,
      p.transients.length,
      (level(y) - level(x)).toFixed(2),
      (level(z) - level(x)).toFixed(2),
    ].join(','),
  )
}
