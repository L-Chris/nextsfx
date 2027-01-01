// Evaluate in the actual test browser against both Rust builds.
;async () => {
  const js = await import('./nextsfx.js')
  const player = await import('./rust-player.js')
  const editor = await import('./engine.js')
  await Promise.all([player.default(), editor.default()])
  function check(condition, what) {
    if (!condition) throw Error(what)
  }
  let max = 0,
    cases = 0
  function compare(bytes) {
    const expected = player.render(bytes)
    const padded = new Uint8Array(bytes.length + 9)
    padded.set(bytes, 4)
    const actual = js.render(padded.subarray(4, -5))
    const again = js.render(bytes.slice().buffer)
    const reference = editor.render(bytes)
    check(actual.length === expected.length, 'length')
    for (let i = 0; i < expected.length; i++) {
      check(actual[i] === again[i] && Math.abs(actual[i]) < 1, 'repeatability or limiter')
      max = Math.max(max, Math.abs(expected[i] - actual[i]), Math.abs(reference[i] - actual[i]))
    }
    cases++
  }
  const list = await (await fetch('./pairs/index.json')).json()
  for (const pair of list) {
    for (const version of ['before', 'after']) {
      const url = './pairs/' + pair.name + '-' + version + '.sfx'
      compare(new Uint8Array(await (await fetch(url)).arrayBuffer()))
    }
  }
  const encode = (patch) => editor.from_text(JSON.stringify(patch))
  const base = { budget: 'K1', samples: 2400, seed: 0, tones: [], noises: [], transients: [] }
  compare(encode(base))
  const times = [0, 1, 13444, 65535]
  const tone = { amp: [0, 1, 1, 0.2], freq: [20, 11900, 500, 1300], decay: 0.5, phase: 0.8, times }
  const hit = { start: 0.02, attack_ms: 0, release_ms: 15, gain: 1, center: 0, bandwidth: 80 }
  const noise = { center: 0, bandwidth: 20, amp: [0.7, 1, 0.8, 1], decay: 0, times, texture: null }
  for (const budget of ['B256', 'K1', 'K4']) {
    for (const sharp of [false, true]) {
      const patch = {
        ...base,
        budget,
        samples: sharp ? 120000 : 2400,
        seed: sharp ? 0xffffffff : 0x9e3779b9,
        tones: [tone, { ...tone, times: [] }],
        noises: [
          noise,
          {
            ...noise,
            center: sharp ? 11900 : 20,
            texture: { rate: 100, depth: 1, phase: 2.4, sharp },
          },
        ],
        transients: [
          hit,
          { ...hit, start: 0.4, center: 3250, attack_ms: 5.5 },
          { ...hit, start: 1 },
        ],
      }
      compare(encode(patch))
    }
  }
  check(max < 1e-5, 'PCM mismatch ' + max)
  // Adversarial, truncated and noncanonical records must fail in both decoders.
  function reject(bytes) {
    for (const render of [js.render, player.render]) {
      let rejected = false
      try {
        render(bytes)
      } catch {
        rejected = true
      }
      check(rejected, 'Invalid record accepted')
    }
  }
  const valid = encode({ ...base, tones: [tone] })
  for (let i = 0; i < valid.length; i++) reject(valid.slice(0, i))
  reject(new Uint8Array([...valid, 0]))
  for (const [pos, value] of [
    [0, 0],
    [3, 49],
    [4, 3],
    [13, 9],
    [14, 5],
    [15, 33],
    [16, 1],
    [17, 0],
    [23, 255],
  ]) {
    const invalid = valid.slice()
    invalid[pos] = value
    reject(invalid)
  }
  const bad = encode({ ...base, noises: [noise] })
  bad[17] |= 0x20
  reject(bad)
  const context = new OfflineAudioContext(1, 4800, 24000)
  const buffer = js.loadSfx(context, valid)
  check(buffer.length === 2400 && buffer.sampleRate === 24000, 'AudioBuffer')
  const voice = js.playSfx(context, buffer)
  check(voice.buffer === buffer, 'reused buffer')
  const output = await context.startRendering()
  check(
    output.getChannelData(0).some((x) => Math.abs(x) > 0.01),
    'silent playback',
  )
  return { cases, max }
}
