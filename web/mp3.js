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

export async function decodeMp3(bytes) {
  const tag = gapless(bytes)
  let decoded
  try {
    const context = new OfflineAudioContext(1, 1, sampleRate)
    decoded = await context.decodeAudioData(bytes.buffer)
  } catch {
    throw Error('无法解码 MP3，请检查文件或尝试其他浏览器')
  }
  // Only trim a full, untrimmed sequence of MPEG frames. Never double-trim.
  const trim = tag && Math.abs(decoded.length - tag.raw) <= 1
  const start = trim ? tag.start : 0
  const length = trim ? tag.length : decoded.length
  if (length < sampleRate / 10 || length > sampleRate * 10)
    throw Error('MP3 解码后的时长需在 0.1 到 10 秒之间')
  return Array.from({ length: decoded.numberOfChannels }, (_, i) =>
    decoded.getChannelData(i).subarray(start, start + length),
  )
}
