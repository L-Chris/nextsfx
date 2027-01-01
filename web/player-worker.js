// Measure the public binary-to-Float32Array APIs. No network, UI, Web Audio
// or message passing is included in a timed batch.
import { render } from './nextsfx.js'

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

function benchmark(bytes, rounds) {
  // Warm both paths, then batch short effects to offset coarse browser clocks.
  let count = 1
  for (;;) {
    const js = timed(render, bytes, count)
    const rs = timed(wasm, bytes, count)
    if (count >= 128 || Math.min(js, rs) >= (rounds === 20 ? 12 : 6)) break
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

onmessage = async ({ data: { bytes, rounds, preview = true } }) => {
  try {
    const a = render(bytes)
    // Send the JS preview even if the browser cannot load WASM.
    if (preview) postMessage({ side: 'A', pcm: a })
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
    if (preview) postMessage({ side: 'B', pcm: b }, [b.buffer])
    const result = benchmark(bytes, rounds === 20 ? 20 : 8)
    postMessage({
      samples: a.length,
      result: { ...result, peak, rms: Math.sqrt(sum / a.length) },
    })
  } catch (error) {
    postMessage({ error: String(error) })
  }
}
