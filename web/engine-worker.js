import init, { wav, render, plot, from_text, to_text, compare, optimize } from './engine.js'

let ready
// A fit has its own worker. Snapshots leave this worker before it can be
// terminated, so Stop needs neither shared memory nor a server with COOP/COEP.
function search({ samples, budget, rounds }) {
  let bytes,
    last = -Infinity
  const history = []
  globalThis.nextsfxProgress = (iteration, error, patch) => {
    if (patch.length) bytes = patch.slice()
    history.push(error)
    const now = performance.now()
    if (iteration === rounds || now - last >= 65) {
      postMessage({ bytes, history, done: iteration === rounds })
      last = now
    }
  }
  optimize(samples, budget, rounds)
}

function downmix(channels) {
  const mono = new Float32Array(channels[0].length)
  for (let i = 0; i < mono.length; i++) {
    let sum = 0
    for (let c = 0; c < channels.length; c++) sum += channels[c][i]
    if (!Number.isFinite(sum)) throw Error('无法解码 MP3，请检查文件或尝试其他浏览器')
    mono[i] = sum / channels.length
  }
  return mono
}

onmessage = async ({ data: msg }) => {
  try {
    await (ready ??= init())
    if (msg.type === 'fit') return search(msg)
    if (msg.type === 'input') {
      const samples = msg.channels ? downmix(msg.channels) : wav(msg.bytes)
      const spectrum = plot(samples)
      postMessage({ id: msg.id, samples, spectrum }, [samples.buffer, spectrum.buffer])
      return
    }
    const bytes = msg.bytes ?? from_text(msg.text)
    const patch = JSON.parse(to_text(bytes))
    const begin = performance.now()
    const samples = render(bytes)
    const ms = performance.now() - begin
    const error = msg.reference ? compare(msg.reference, samples) : null
    const spectrum = plot(samples)
    postMessage({ id: msg.id, samples, spectrum, bytes, patch, ms, error }, [
      bytes.buffer,
      samples.buffer,
      spectrum.buffer,
    ])
  } catch (e) {
    postMessage({ id: msg.id, failure: String(e) })
  }
}
