const sampleRate = 24000

// Web Audio handles the codec. Some decoders include the encoder's padding.
// Read the optional Xing/Info frame count and LAME-compatible gapless tag
// before decodeAudioData detaches the buffer. See FFmpeg libavformat/mp3dec.c.
function gapless(bytes) {
  const text = (p, n) => String.fromCharCode(...bytes.subarray(p, p + n))
  let p = 0
  if (text(0, 3) === 'ID3') {
    for (const byte of bytes.subarray(6, 10)) p = p * 128 + (byte & 127)
    p += 10
  }
  if (bytes[p] !== 255 || (bytes[p + 1] & 0xe6) !== 0xe2) return
  const version = (bytes[p + 1] >> 3) & 3
  const mono = bytes[p + 3] >> 6 === 3
  const rate = [44100, 48000, 32000][(bytes[p + 2] >> 2) & 3] / [4, 0, 2, 1][version]
  if (!Number.isFinite(rate)) return
  p += 4 + (version === 3 ? (mono ? 17 : 32) : mono ? 9 : 17)
  if (!['Xing', 'Info'].includes(text(p, 4)) || p + 12 > bytes.length) return
  const data = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
  const flags = data.getUint32(p + 4)
  if (!(flags & 1)) return
  const raw = data.getUint32(p + 8) * (version === 3 ? 1152 : 576)
  p += 12 + (flags & 2 ? 4 : 0) + (flags & 4 ? 100 : 0) + (flags & 8 ? 4 : 0)
  if (p + 24 > bytes.length || !['LAME', 'Lavc', 'Lavf'].includes(text(p, 4))) return
  const delay = (bytes[p + 21] << 4) | (bytes[p + 22] >> 4)
  const padding = ((bytes[p + 22] & 15) << 8) | bytes[p + 23]
  const length = raw - delay - padding
  if (length > 0 && delay + padding > 0) {
    const frames = (n) => Math.round((n * sampleRate) / rate)
    return { raw: frames(raw), start: frames(delay), length: frames(length) }
  }
}

const invalidOgg = '无法解码 OGG，请检查文件是否为 Vorbis 或 Opus，或尝试其他浏览器'

// Short Vorbis clips can decode a partial block short or long. Read the final
// granule of a single audio stream before Web Audio detaches the buffer.
// Ogg framing: RFC 3533 §6. Opus uses a 48 kHz clock (RFC 7845 §4.3).
function oggFrames(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
  const uint32 = (offset) => view.getUint32(offset, true)
  let rate, serial
  let skip = 0
  for (let page = 0; page + 27 <= bytes.length;) {
    if (uint32(page) !== 0x5367674f || bytes[page + 4] !== 0) break // OggS
    const flags = bytes[page + 5]
    const body = page + 27 + bytes[page + 26]
    if (body > bytes.length) break
    let end = body
    for (let i = page + 27; i < body; i++) end += bytes[i]
    if (end > bytes.length) break
    if (page === 0) {
      if (!(flags & 2) || end - body < 19) break
      serial = uint32(page + 14)
      const codec = String.fromCharCode(...bytes.subarray(body, body + 8))
      if (codec.startsWith('\x01vorbis')) rate = uint32(body + 12)
      else if (codec === 'OpusHead') {
        rate = 48000
        skip = view.getUint16(body + 10, true)
      }
      if (!rate) break
    }
    if (uint32(page + 14) !== serial) break
    if (flags & 4) {
      if (end !== bytes.length) break
      const last = Number(view.getBigInt64(page + 6, true))
      return Math.round(((last - skip) * sampleRate) / rate)
    }
    page = end
  }
  throw Error(invalidOgg)
}

function checkDuration(length) {
  if (length < sampleRate / 10 || length > sampleRate * 10)
    throw Error('音频解码后的时长需在 0.1 到 10 秒之间')
}

export async function decodeCompressed(bytes, format) {
  const ogg = format === 'ogg'
  const tag = ogg ? null : gapless(bytes)
  const frames = ogg ? oggFrames(bytes) : null
  if (ogg) checkDuration(frames)
  let decoded
  try {
    const context = new OfflineAudioContext(1, 1, sampleRate)
    decoded = await context.decodeAudioData(bytes.buffer)
  } catch {
    throw Error(ogg ? invalidOgg : '无法解码 MP3，请检查文件或尝试其他浏览器')
  }
  // Only trim a full, untrimmed sequence of MPEG frames. Never double-trim.
  const trim = tag && Math.abs(decoded.length - tag.raw) <= 1
  const start = trim ? tag.start : 0
  const length = trim ? tag.length : (frames ?? decoded.length)
  if (!ogg) checkDuration(length)
  // Never fill a substantial gap in a damaged file with silence.
  if (ogg && Math.abs(decoded.length - length) > sampleRate * 0.05) throw Error(invalidOgg)
  return Array.from({ length: decoded.numberOfChannels }, (_, i) => {
    const channel = decoded.getChannelData(i).subarray(start, start + length)
    if (channel.length === length) return channel
    const padded = new Float32Array(length)
    padded.set(channel)
    return padded
  })
}
