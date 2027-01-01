// nextsfx · MIT · https://github.com/L-Chris/nextsfx
/*
MIT License

Copyright (c) 2026 nextsfx contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
*/
// Standalone SFX2 player. No imports, DOM, fetch or WebAssembly required.
// Keep the quantization and f32 mix boundaries in sync with crates/core.
export const SAMPLE_RATE = 24000
const dt = 1 / SAMPLE_RATE
const tau = 2 * Math.PI
const f32 = Math.fround

function check(ok) {
  if (!ok) throw new RangeError('Invalid SFX2 patch')
}

function decode(input) {
  const bytes = input instanceof ArrayBuffer ? new Uint8Array(input) : input
  check(bytes instanceof Uint8Array && bytes.length >= 16)
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
  check(view.getUint32(0) === 0x53465832) // SFX2
  const budget = bytes[4]
  const seed = view.getUint32(5, true)
  const samples = view.getUint32(9, true)
  const nt = bytes[13],
    nn = bytes[14],
    nh = bytes[15]
  check(budget <= 2 && bytes.length <= 256 * 4 ** budget)
  check(samples >= 2400 && samples <= 120000)
  check(nt <= 4 << budget && nn <= 2 << budget && nh <= 32)

  let offset = 16
  const fb = 16 + 4 * budget,
    ab = 8 + 4 * budget
  function uint(bits) {
    const size = Math.ceil(bits / 8)
    check(offset + size <= bytes.length)
    let value = bytes[offset++]
    if (size > 1) value |= bytes[offset++] << 8
    if (size > 2) value |= bytes[offset++] << 16
    check(value < 1 << bits)
    return value
  }
  const linear = (bits, max = 1) => f32((uint(bits) / ((1 << bits) - 1)) * max)
  const log = (bits, low, high) => f32(low * (high / low) ** (uint(bits) / ((1 << bits) - 1)))
  const center = (bits) => {
    const v = uint(bits)
    return v === 0 ? 0 : f32(20 * 595 ** ((v - 1) / ((1 << bits) - 2)))
  }
  function grid(n, explicit, uniform) {
    const times = new Float64Array(n)
    const duration = samples / SAMPLE_RATE
    for (let i = 1; i < n - 1; i++) {
      const u = i / (n - 1)
      times[i] = (explicit ? uint(16) / 65535 : uniform ? u : u * u) * duration
      check(times[i] > times[i - 1] && times[i] < duration)
    }
    times[n - 1] = duration
    return times
  }

  const tones = [],
    noises = [],
    hits = []
  for (let i = 0; i < nt; i++) {
    const tag = uint(8),
      n = tag & 127
    check(n >= 2)
    const times = grid(n, tag & 128, false)
    const freq = new Float32Array(n),
      amp = new Float32Array(n)
    for (let j = 0; j < n; j++) freq[j] = log(fb, 20, 11900)
    for (let j = 0; j < n; j++) amp[j] = linear(ab)
    tones.push({ times, freq, amp, decay: linear(ab, 100), phase: linear(ab, f32(tau)) })
  }
  for (let i = 0; i < nn; i++) {
    const tag = uint(16),
      n = tag & 8191
    const texture = tag & 0x4000,
      sharp = tag & 0x2000
    check(n >= 2 && n <= 512 && (!sharp || texture))
    const times = grid(n, tag & 0x8000, texture)
    const hz = center(fb),
      width = log(fb, 20, 12000),
      decay = linear(ab, 100)
    const rate = texture ? linear(16, 100) : 0
    const depth = texture ? linear(8) : 0
    const phase = texture ? linear(8, f32(tau)) : 0
    const amp = new Float32Array(n)
    for (let j = 0; j < n; j++) amp[j] = texture ? linear(8) ** 2 : linear(ab)
    noises.push({ times, amp, hz, width, decay, rate, depth, phase, sharp })
  }
  for (let i = 0; i < nh; i++) {
    hits.push({
      start: linear(16),
      attack: linear(8, 50),
      release: log(16, 1, 1000),
      gain: linear(16),
      hz: center(16),
      width: log(16, 20, 12000),
    })
  }
  check(offset === bytes.length)
  return { samples, seed, tones, noises, hits }
}

// Evaluate the two curves on their shared piecewise-linear time grid.
function tone(out, { times, freq, amp, decay, phase }) {
  const step = Math.exp(-decay * dt)
  let level = 1,
    k = 0
  for (let i = 1; i < times.length; i++) {
    const t0 = times[i - 1],
      t1 = times[i]
    const a = amp[i - 1],
      da = amp[i] - a,
      hz = freq[i - 1],
      df = freq[i] - hz
    for (; k < out.length && k * dt < t1; k++) {
      const u = (k * dt - t0) / (t1 - t0)
      out[k] += f32((a + da * u) * level * Math.sin(phase))
      phase += tau * (hz + df * u) * dt
      if (phase >= tau) phase -= tau
      level *= step
    }
  }
}

// f64 state and input history include the warm-up prefix.
function bandpass(data, hz, q) {
  const w = (tau * hz) / SAMPLE_RATE
  const alpha = Math.sin(w) / (2 * q),
    a0 = 1 + alpha
  const a1 = (-2 * Math.cos(w)) / a0,
    a2 = (1 - alpha) / a0
  const b0 = alpha / a0
  let x1 = 0,
    x2 = 0,
    y1 = 0,
    y2 = 0
  for (let i = 0; i < data.length; i++) {
    const x = data[i]
    const y = b0 * x - b0 * x2 - a1 * y1 - a2 * y2
    data[i] = y
    x2 = x1
    x1 = x
    y2 = y1
    y1 = y
  }
}

// Cascade three biquads per edge in a single pass. Each output history
// doubles as the input history for the next section.
function butterworth(data, hz, sign) {
  const w = (tau * hz) / SAMPLE_RATE
  function section(i) {
    const q = 0.5 / Math.cos(((2 * i + 1) * Math.PI) / 12)
    const alpha = Math.sin(w) / (2 * q),
      a0 = 1 + alpha
    const b = (1 - sign * Math.cos(w)) / (2 * a0)
    return [b, 2 * sign * b, (-2 * Math.cos(w)) / a0, (1 - alpha) / a0]
  }
  const [b, b1, a1, a2] = section(0)
  const [d, d1, c1, c2] = section(1)
  const [f, f1, e1, e2] = section(2)
  let x1 = 0,
    x2 = 0,
    u1 = 0,
    u2 = 0,
    v1 = 0,
    v2 = 0,
    y1 = 0,
    y2 = 0
  for (let i = 0; i < data.length; i++) {
    const x = data[i]
    const u = b * x + b1 * x1 + b * x2 - a1 * u1 - a2 * u2
    const v = d * u + d1 * u1 + d * u2 - c1 * v1 - c2 * v2
    const y = f * v + f1 * v1 + f * v2 - e1 * y1 - e2 * y2
    data[i] = y
    x2 = x1
    x1 = x
    u2 = u1
    u1 = u
    v2 = v1
    v1 = v
    y2 = y1
    y1 = y
  }
}

function noise(data, { hz, width, sharp }, seed, index) {
  let x = seed ^ Math.imul(0x9e3779b9, index + 1)
  x = Math.imul(x ^ (x >>> 16), 0x85ebca6b)
  x = Math.imul(x ^ (x >>> 13), 0xc2b2ae35)
  x = x ^ (x >>> 16) || 0x6d2b79f5
  for (let i = 0; i < data.length; i++) {
    x ^= x << 13
    x ^= x >>> 17
    x ^= x << 5
    data[i] = (x >>> 8) / 8388608 - 1
  }
  if (!hz) return
  if (!sharp) return bandpass(data, hz, hz / width)
  const low = Math.max(10, f32(hz - width / 2))
  const high = Math.min(11990, f32(hz + width / 2))
  butterworth(data, low, -1)
  butterworth(data, high, 1)
}

function rms(data, start, count) {
  let sum = 0
  for (let i = start; i < start + count; i++) sum += data[i] * data[i]
  return Math.sqrt(sum / count)
}

function bed(out, scratch, layer, seed, index) {
  const { times, amp, decay, rate, depth, phase } = layer
  const skip = layer.hz && layer.sharp ? 512 : 0
  const src = scratch.subarray(0, out.length + skip)
  noise(src, layer, seed, index)
  const power = rms(src, skip, out.length)
  if (power < 1e-12) return
  const scale = 0.5 / power
  const step = Math.exp(-decay * dt)
  const sn = Math.sin(rate * dt * tau),
    cs = Math.cos(rate * dt * tau)
  let m = Math.sin(phase),
    c = Math.cos(phase),
    level = 1,
    k = 0
  for (let i = 1; i < times.length; i++) {
    const t0 = times[i - 1],
      t1 = times[i],
      a = amp[i - 1],
      da = amp[i] - a
    for (; k < out.length && k * dt < t1; k++) {
      const env = (a + da * ((k * dt - t0) / (t1 - t0))) * level
      out[k] += f32(f32(src[k + skip]) * scale * env * (1 + depth * m))
      const next = m * cs + c * sn
      c = c * cs - m * sn
      m = next
      level *= step
    }
  }
}

function hit(out, scratch, layer, seed, index) {
  const start = Math.round(f32(layer.start * (out.length - 1)))
  const attack = layer.attack * 24,
    release = layer.release * 24
  const n = Math.min(out.length - start, Math.ceil(attack + 9 * release))
  const src = scratch.subarray(0, 384 + n)
  noise(src, layer, seed, index + 64)
  const gain = (0.5 * layer.gain) / Math.max(rms(src, 0, 384), 1e-10)
  const step = Math.exp(-1 / release)
  let tail = 1
  for (let i = 0; i < n; i++) {
    const env = i < attack ? i / attack : tail
    out[start + i] += f32(src[i + 384] * gain * env)
    if (i >= attack) tail *= step
  }
}

/** Decode a Uint8Array or ArrayBuffer and return mono Float32Array PCM at 24 kHz. */
export function render(bytes) {
  const { samples, seed, tones, noises, hits } = decode(bytes)
  const out = new Float32Array(samples)
  for (const layer of tones) tone(out, layer)
  if (noises.length || hits.length) {
    const scratch = new Float64Array(samples + 512)
    noises.forEach((layer, i) => bed(out, scratch, layer, seed, i))
    hits.forEach((layer, i) => hit(out, scratch, layer, seed, i))
  }
  const knee = f32(0.8),
    width = f32(0.2),
    ceiling = 1 - 2 ** -24
  for (let k = 0; k < samples; k++) {
    const x = out[k],
      a = Math.abs(x)
    if (a > knee) {
      const soft = f32(knee + f32(width * f32(Math.tanh(f32((a - knee) / width)))))
      out[k] = Math.sign(x) * Math.min(ceiling, soft)
    }
  }
  return out
}

/** Create once per sound, then reuse the AudioBuffer across plays. */
export function loadSfx(context, bytes) {
  const pcm = render(bytes)
  const buffer = context.createBuffer(1, pcm.length, SAMPLE_RATE)
  buffer.copyToChannel(pcm, 0)
  return buffer
}

/** Play a cached buffer, allowing overlapping voices and custom routing. */
export function playSfx(context, buffer, output = context.destination) {
  const source = context.createBufferSource()
  source.buffer = buffer
  source.connect(output)
  source.start()
  return source
}
