// Measure the public binary-to-Float32Array APIs. No network, UI, Web Audio
// or message passing is included in a timed batch.
import { render } from './resfx.js'

let wasm
async function rust() {
  const module = await import('./rust-player.js')
  await module.default()
  return module.render
}

function timed(fn, bytes, count) {
  const start = performance.now()
  for (let i = 0; i < count; i++) fn(bytes)
  return performance.now() - start
}

function median(values) {
  const sorted = [...values].sort((a, b) => a - b)
  const mid = sorted.length / 2
  return (sorted[mid - 1] + sorted[mid]) / 2
}

function benchmark(bytes) {
  const rounds = 20
  // Warm both paths, then batch short effects to offset coarse browser clocks.
  let count = 1
  for (;;) {
    const js = timed(render, bytes, count)
    const rs = timed(wasm, bytes, count)
    if (count >= 128 || Math.min(js, rs) >= 12) break
    count *= 2
  }
  const js = [],
    rs = []
  for (let i = 0; i < rounds; i++) {
    if (i % 2 === 0) js.push(timed(render, bytes, count) / count)
    rs.push(timed(wasm, bytes, count) / count)
    if (i % 2 !== 0) js.push(timed(render, bytes, count) / count)
  }
  return { js: median(js), rust: median(rs), count, rounds }
}

onmessage = async ({ data: { bytes } }) => {
  try {
    const a = render(bytes)
    wasm ??= await rust()
    const b = wasm(bytes)
    if (b.length !== a.length) throw Error('length mismatch')
    let peak = 0,
      sum = 0
    for (let i = 0; i < a.length; i++) {
      const delta = a[i] - b[i]
      peak = Math.max(peak, Math.abs(delta))
      sum += delta * delta
    }
    if (!Number.isFinite(sum)) throw Error('non-finite output')
    const result = benchmark(bytes)
    postMessage({
      samples: a.length,
      result: { ...result, peak, rms: Math.sqrt(sum / a.length) },
    })
  } catch (error) {
    postMessage({ error: String(error) })
  }
}
