const mint = '#5de6be',
  lilac = '#b49aff',
  grid = '#242b36'
function surface(canvas) {
  const w = canvas.clientWidth,
    h = canvas.clientHeight
  const ratio = window.devicePixelRatio || 1
  canvas.width = Math.round(w * ratio)
  canvas.height = Math.round(h * ratio)
  const ctx = canvas.getContext('2d')
  ctx.scale(ratio, ratio)
  ctx.font = '10px ui-monospace, monospace'
  ctx.textBaseline = 'middle'
  ctx.fillStyle = '#8995a9'
  return { ctx, w, h }
}

function line(c, x, y, x2, y2, color = grid) {
  c.beginPath()
  c.moveTo(x, y)
  c.lineTo(x2, y2)
  c.strokeStyle = color
  c.stroke()
}

export function waveform(el, x, active = false, mini = false, peak = 0) {
  const { ctx: c, w, h } = surface(el)
  if (!w || !h) return
  const y = mini ? h / 2 : h / 2 + 7
  const color = mini ? (active ? mint : '#8190a8') : el.id === 'waveA' ? mint : lilac
  if (!mini) {
    for (let i = 1; i < 20; i++) line(c, (i * w) / 20, 0, (i * w) / 20, h, i % 4 ? '#181e27' : '#242c38')
    line(c, 0, y, w, y, color + '66')
  }
  if (!x) return
  // Peak preservation keeps short attacks visible even on narrow screens.
  if (!peak) for (const v of x) peak = Math.max(0.001, peak, Math.abs(v))
  const scale = (mini ? h * 0.46 : (h - 31) * 0.46) / peak
  const step = mini ? 3 : 1
  c.fillStyle = color
  for (let px = 0; px < w; px += step) {
    let low = 0,
      high = 0
    const end = Math.min(x.length, Math.ceil(((px + step) * x.length) / w))
    for (let k = Math.floor((px * x.length) / w); k < end; k++) {
      low = Math.min(low, x[k])
      high = Math.max(high, x[k])
    }
    if (mini) {
      const height = Math.max(2, h * 0.9 * Math.sqrt(Math.min(1, (high - low) / (2 * peak))))
      c.fillRect(px, y - height / 2, 1.7, height)
    } else c.fillRect(px, y - high * scale, 1, Math.max(1, (high - low) * scale))
  }
}

function trace(c, coords, color, bottom, fill = true) {
  if (!coords.length) return
  c.beginPath()
  for (const [x, y] of coords) c.lineTo(x, y)
  c.strokeStyle = color
  c.lineWidth = 1.45
  c.lineJoin = 'round'
  c.stroke()
  if (!fill) return
  const fade = c.createLinearGradient(0, 0, 0, bottom)
  fade.addColorStop(0, color + '4a')
  fade.addColorStop(1, color + '03')
  c.lineTo(coords.at(-1)[0], bottom)
  c.lineTo(coords[0][0], bottom)
  c.closePath()
  c.fillStyle = fade
  c.fill()
}

export function chart(el, a, b, history, loss) {
  const { ctx: c, w, h } = surface(el)
  const x0 = 37,
    y0 = 9,
    dx = w - x0 - 16,
    dy = h - 33,
    bottom = y0 + dy
  if (dx <= 0 || dy <= 0) return
  const min = loss ? Math.min(...history, history[0] ?? 0) : -100
  const max = loss ? Math.max(...history, min + 0.001) : 0
  const height = (v) => y0 + dy * Math.max(0, Math.min(1, (max - v) / (max - min)))
  for (let i = 0; i <= 4; i++) {
    const y = y0 + (dy * i) / 4
    line(c, x0, y, x0 + dx, y)
    c.textAlign = 'right'
    c.fillText((max - ((max - min) * i) / 4).toFixed(loss ? 2 : 0), x0 - 8, y)
  }
  const bands = [20, 50, 100, 200, 500, 1000, 2000, 5000, 12000]
  const xFor = (hz) => x0 + (dx * Math.log(hz / 20)) / Math.log(600)
  const count = Math.max(1, history.length - 1)
  const labels = loss ? [...new Set([0, 1, 2, 3, 4].map((i) => Math.round((count * i) / 4)))] : bands
  labels.forEach((v, i) => {
    if (dx < 370 && !loss && i % 2) return
    const x = loss ? x0 + (dx * v) / count : xFor(v)
    line(c, x, y0, x, bottom)
    c.textAlign = 'center'
    c.fillText(!loss && v >= 1000 ? v / 1000 + 'k' : v, x, bottom + 16)
  })
  if (loss) {
    trace(
      c,
      history.map((v, i) => [x0 + (dx * i) / count, height(v)]),
      mint,
      bottom,
    )
    if (!history.length) {
      c.textAlign = 'center'
      c.fillText('开始拟合后显示误差变化', x0 + dx / 2, y0 + dy / 2)
    }
    return
  }
  // Retain the tallest bin in each horizontal pixel.
  for (const [data, color] of [
    [a, mint],
    [b, lilac],
  ]) {
    if (!data) continue
    const path = []
    for (let i = 2; i < data.length; i++) {
      const x = Math.round(xFor((i * 12000) / (data.length - 1))),
        y = height(data[i])
      if (path.at(-1)?.[0] === x) path.at(-1)[1] = Math.min(path.at(-1)[1], y)
      else path.push([x, y])
    }
    trace(c, path, color, bottom)
  }
}

export function envelope(canvas, values, index, freq) {
  const { ctx: c, w, h } = surface(canvas)
  if (!values) return
  for (let i = 1; i <= 3; i++) line(c, 0, (i * h) / 4, w, (i * h) / 4)
  for (let i = 1; i < 8; i++) line(c, (i * w) / 8, 0, (i * w) / 8, h)
  // Evenly spaced handles correspond to the patch's quadratic time grid.
  const points = values.map((v, i) => [
    6 + ((w - 12) * i) / (values.length - 1),
    h - 6 - (h - 12) * (freq ? Math.log(v / 20) / Math.log(595) : v),
  ])
  trace(c, points, lilac, h)
  points.forEach(([x, y], i) => {
    c.fillStyle = i === index ? 'white' : lilac
    c.beginPath()
    c.arc(x, y, i === index ? 3.7 : 2, 0, 2 * Math.PI)
    c.fill()
  })
}
