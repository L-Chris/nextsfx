import { language, t } from './i18n.js'
import { library, label, selectSample } from './library.js'
import { icon } from './icons.js'
import { waveform, chart } from './plots.js'
import { player } from './audio.js'
import { decodeCompressed } from './compressed.js'
import { editor } from './editor.js'
import { worker, rpcWorker } from './rpc.js'

const $ = (id) => document.getElementById(id)
const fileLimits = {
  wav: 64 * 1024 * 1024,
  mp3: 2 * 1024 * 1024,
  ogg: 2 * 1024 * 1024,
  json: 1024 * 1024,
  sfx: 4096,
}
const bytesFor = { B256: 256, K1: 1024, K4: 4096 }
const fmtSize = (n) => (n >= 1024 ? (n / 1024).toFixed(1) + ' KB' : n + ' B')
let original,
  result,
  saved,
  budget = 1024,
  history = [],
  showLoss = false,
  title = '',
  filename = ''
let job,
  generation = 0,
  loadId = 0,
  editTimer,
  noticeTimer,
  activeSample
function notice(message) {
  const error = message instanceof Error ? message.message : String(message)
  let text = t(error)
  if (language === 'en' && /[一-鿿]/.test(text))
    text = t(error.includes('WAV') ? '无法读取音频' : '无法读取参数文件')
  if (
    language === 'zh' &&
    /sfx|invalid|unknown field|expected|non-canonical|magic|budget|truncated/i.test(error) &&
    !/[一-鿿]/.test(error)
  )
    text = t('无法读取参数文件')
  $('notice').textContent = text
  $('notice').hidden = false
  clearTimeout(noticeTimer)
  noticeTimer = setTimeout(() => ($('notice').hidden = true), 5000)
}
const render = rpcWorker()
const duration = () => (original ?? result)?.samples.length / 24000 || 0
let lastTransport = ''
const sound = player((side, playing, seconds, loop) => {
  const d = duration()
  $('time').textContent = seconds.toFixed(3) + ' / ' + d.toFixed(3) + ' s'
  $('cursor').hidden = !seconds
  $('cursor').style.left = (d ? (100 * seconds) / d : 0) + '%'
  if (lastTransport === side + playing + loop) return
  lastTransport = side + playing + loop
  $('loop').setAttribute('aria-pressed', loop)
  for (const key of ['A', 'B']) {
    const btn = $('play' + key),
      on = side === key && playing
    btn.classList.toggle('playing', on)
    btn.querySelector('i').innerHTML = icon(on ? 'pause' : 'play')
    btn.querySelector('span').textContent = t(
      (on ? '暂停' : '播放') + (key === 'A' ? '原声' : '合成'),
    )
  }
}, notice)

function drawChart() {
  chart($('graph'), original?.spectrum, result?.spectrum, history, showLoss)
  $('delta').textContent = history.length
    ? history[0].toFixed(3) + ' → ' + history.at(-1).toFixed(3)
    : '—'
}
function draw() {
  // Fixed common scale keeps the reference unchanged throughout a fit.
  const peak = Math.max(original?.peak ?? 0, 1)
  waveform($('waveA'), original?.samples, peak)
  waveform($('waveB'), result?.samples, peak)
  const ticks = Array.from({ length: 6 }, (_, i) => {
    const span = document.createElement('span')
    span.textContent = ((i * duration()) / 5).toFixed(2) + 's'
    return span
  })
  $('ticks').replaceChildren(...ticks)
  drawChart()
}
function update() {
  $('title').textContent = title
  $('title').title = filename
  $('filename').textContent = title !== filename ? filename : ''
  $('playA').disabled = !original
  $('playB').disabled = $('export').disabled = !result
  $('switch').disabled = !original || !result
  $('fit').disabled = !original
  $('fit').classList.toggle('stopping', !!job)
  $('fit').querySelector('span').textContent = t(job ? '停止优化' : '开始拟合')
  $('fit').querySelector('i').innerHTML = icon(job ? 'stop' : 'spark')
  $('rounds').disabled = !!job || !original
  $('reset').disabled = !saved || !!job
  $('editor').disabled =
    !!job ||
    !result ||
    !(result.patch.tones.length + result.patch.noises.length + result.patch.transients.length)
  $('original').textContent = $('sourceSize').textContent = original ? fmtSize(original.size) : '—'
  $('packed').textContent = $('patchSize').textContent = result ? result.bytes.length + ' B' : '—'
  $('ratio').textContent =
    original && result ? (original.size / result.bytes.length).toFixed(1) + '×' : '—'
  $('error').textContent = result?.error?.toFixed(4) ?? '—'
  $('latency').textContent = result ? result.ms.toFixed(2) + ' ms' : '—'
  for (const b of $('budgets').children) {
    b.setAttribute('aria-pressed', +b.dataset.budget === budget)
    b.disabled = !original
  }
  draw()
}
function status(label, step = 0, total = 0) {
  $('status').dataset.message = label
  $('status').textContent = t(label)
  $('progress').textContent = total ? step + ' / ' + total : ''
  $('bar').max = total || 1
  $('bar').value = step
}
function accept(data, resetEditor) {
  result = data
  sound.set('B', data.samples)
  if (resetEditor) edit.load(data.patch)
  update()
}
const edit = editor((patch) => {
  clearTimeout(editTimer)
  const token = ++generation
  $('export').disabled = true
  editTimer = setTimeout(async () => {
    try {
      const next = await render({ text: JSON.stringify(patch), reference: original?.samples })
      if (token !== generation) return
      accept(next, false)
      status('已编辑')
    } catch (e) {
      if (token === generation) {
        notice(e)
        update()
      }
    }
  }, 35)
})
function invalidate() {
  ++generation
  clearTimeout(editTimer)
  job?.terminate()
  job = null
}
function stop() {
  const steps = history.length - 1
  invalidate()
  if (result) saved = result
  edit.load(result?.patch)
  status(result ? '已停止 · 保留最佳参数' : '已停止', Math.max(steps, 0), +$('rounds').value)
  update()
}
function fit() {
  if (!original) return
  invalidate()
  const token = generation,
    rounds = +$('rounds').value
  history = []
  result = saved = null
  sound.set('B', null)
  edit.load(null)
  status('分析中', 0, rounds)
  job = worker()
  update()
  const fail = (e) => {
    if (token !== generation) return
    stop()
    status('拟合失败')
    notice(e)
  }
  job.onerror = () => fail('无法运行拟合，请刷新重试')
  job.onmessage = async ({ data }) => {
    if (token !== generation) return
    if (data.failure) return fail(data.failure)
    try {
      const frame = await render({ bytes: data.bytes })
      if (token !== generation) return
      history = data.history
      const step = history.length - 1
      frame.error = history.at(-1)
      if (data.done) {
        job.terminate()
        job = null
        saved = frame
      }
      status(data.done ? '拟合完成' : '优化中', step, rounds)
      accept(frame, data.done || !result)
    } catch (e) {
      fail(e)
    }
  }
  job.postMessage({ type: 'fit', samples: original.samples, budget, rounds })
}
$('fit').onclick = () => (job ? stop() : fit())
$('reset').onclick = () => {
  if (!saved) return
  invalidate()
  accept(saved, true)
  status('已恢复参数')
}
$('budgets').onclick = ({ target }) => {
  if (!target.dataset.budget || +target.dataset.budget === budget) return
  budget = +target.dataset.budget
  fit()
}

function load(data, name, label, sample) {
  menu(false)
  invalidate()
  sound.stop()
  history = []
  title = label
  filename = name
  activeSample = sample
  $('compare').href = './compare.html' + (sample ? '#' + sample : '')
  selectSample(sample)
  original = data.patch ? null : data
  result = saved = null
  sound.set('A', original?.samples)
  if (original) fit()
  else {
    budget = bytesFor[data.patch.budget]
    saved = data
    accept(data, true)
    status('已导入独立参数')
  }
}
const peakOf = (pcm) => pcm.reduce((peak, value) => Math.max(peak, Math.abs(value)), 0.001)
async function readWav(bytes) {
  const data = await render({ type: 'input', bytes })
  return { ...data, peak: peakOf(data.samples), size: bytes.byteLength }
}
// decodeAudioData detaches its input, so retain the original compressed size.
async function readCompressed(bytes, format) {
  const size = bytes.byteLength
  const channels = await decodeCompressed(bytes, format)
  const data = await render({ type: 'input', channels })
  return { ...data, peak: peakOf(data.samples), size }
}
async function openFile(file) {
  if (!file) return
  loading?.abort()
  $('samples').removeAttribute('aria-busy')
  const id = ++loadId
  try {
    const ext = file.name.split('.').pop().toLowerCase()
    const format = ['ogg', 'oga', 'opus'].includes(ext) ? 'ogg' : ext
    const max = fileLimits[format]
    if (typeof max !== 'number') throw Error('请选择 WAV、MP3、OGG、.sfx 或 JSON 文件')
    if (file.size > max) throw Error('文件过大，请检查时长或参数预算')
    const bytes = new Uint8Array(await file.arrayBuffer())
    if (id !== loadId) return
    let data
    if (format === 'wav') data = await readWav(bytes)
    else if (format === 'mp3' || format === 'ogg') data = await readCompressed(bytes, format)
    else data = await render(format === 'sfx' ? { bytes } : { text: new TextDecoder().decode(bytes) })
    if (id === loadId) load(data, file.name, file.name)
  } catch (e) {
    if (id === loadId) notice(e)
  }
}
$('import').onclick = () => $('file').click()
$('file').onchange = ({ target }) => {
  openFile(target.files[0])
  target.value = ''
}
window.ondragover = (e) => {
  e.preventDefault()
  document.body.classList.add('drag')
}
window.ondragleave = (e) => {
  if (!e.relatedTarget) document.body.classList.remove('drag')
}
window.ondrop = (e) => {
  e.preventDefault()
  document.body.classList.remove('drag')
  openFile(e.dataTransfer.files[0])
}
let loading
library(async (id) => {
  const seq = ++loadId
  loading?.abort()
  loading = new AbortController()
  const list = $('samples')
  list.setAttribute('aria-busy', 'true')
  try {
    const response = await fetch('./samples/' + id + '.wav', { signal: loading.signal })
    if (!response.ok) throw Error(t('无法加载音效'))
    const data = await readWav(new Uint8Array(await response.arrayBuffer()))
    if (seq === loadId) load(data, id.replace('/', '-') + '.wav', label(id), id)
  } catch (e) {
    if (seq === loadId) {
      notice(e)
      if (!original && !result) status('请重试或导入文件')
    }
  } finally {
    if (seq === loadId) list.removeAttribute('aria-busy')
  }
})

window.addEventListener('resfx-language', () => {
  if (activeSample) title = label(activeSample)
  const msg = $('status').dataset.message
  if (msg) $('status').textContent = t(msg)
  for (const key of ['A', 'B']) {
    const btn = $('play' + key)
    btn.querySelector('span').textContent = t(
      (btn.classList.contains('playing') ? '暂停' : '播放') + (key === 'A' ? '原声' : '合成'),
    )
  }
  $('graph').title = t(
    showLoss ? '横轴为迭代轮次，纵轴为历史最佳损失' : '横轴为频率 (Hz)，纵轴为幅度 (dBFS)',
  )
  $('notice').hidden = true
  edit.translate()
  update()
})

$('playA').onclick = () => sound.play('A', true)
$('playB').onclick = () => sound.play('B', true)
$('switch').onclick = sound.swap
$('loop').onclick = sound.repeat
for (const el of [$('waveA'), $('waveB')])
  el.onclick = (e) => sound.seek((duration() * e.offsetX) / el.clientWidth)
for (const tab of ['spectrum', 'loss'])
  $(tab).onclick = () => {
    showLoss = tab === 'loss'
    $('graph').title = t(
      showLoss ? '横轴为迭代轮次，纵轴为历史最佳损失' : '横轴为频率 (Hz)，纵轴为幅度 (dBFS)',
    )
    $('key').hidden = showLoss
    $('delta').hidden = !showLoss
    $('loss').setAttribute('aria-pressed', showLoss)
    $('spectrum').setAttribute('aria-pressed', !showLoss)
    drawChart()
  }
function menu(open) {
  $('formats').hidden = !open
  $('export').setAttribute('aria-expanded', open)
}
$('export').onclick = () => menu($('formats').hidden)
document.addEventListener('click', (e) => {
  if (!e.target.closest('.exports')) menu(false)
})
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape') {
    menu(false)
    if (job) stop()
    return
  }
  if (e.ctrlKey || e.altKey || e.metaKey || e.repeat || e.target.matches('input,select')) return
  const k = e.key.toLowerCase()
  if (k === ' ' && !e.target.matches('button')) {
    e.preventDefault()
    sound.play(undefined, true)
  }
  const control = { a: 'playA', b: 'playB', s: 'switch', l: 'loop' }[k]
  if (control) $(control).click()
})
function wavFile(pcm) {
  const data = new DataView(new ArrayBuffer(44 + pcm.length * 2))
  const u32 = (i, v) => data.setUint32(i, v, true)
  function text(i, s) {
    for (let j = 0; j < s.length; j++) data.setUint8(i + j, s.charCodeAt(j))
  }
  text(0, 'RIFF')
  u32(4, data.byteLength - 8)
  text(8, 'WAVEfmt ')
  u32(16, 16)
  data.setUint16(20, 1, true)
  data.setUint16(22, 1, true)
  u32(24, 24000)
  u32(28, 48000)
  data.setUint16(32, 2, true)
  data.setUint16(34, 16, true)
  text(36, 'data')
  u32(40, pcm.length * 2)
  pcm.forEach((v, i) => data.setInt16(44 + i * 2, Math.round(32767 * v), true))
  return data
}
$('formats').onclick = (e) => {
  const format = e.target.closest('button')?.dataset.save
  if (!result || !format || $('export').disabled) return
  const payload =
    format === 'sfx'
      ? result.bytes
      : format === 'json'
        ? JSON.stringify(result.patch, null, 2)
        : wavFile(result.samples)
  const url = URL.createObjectURL(
    new Blob([payload], {
      type: { sfx: 'application/octet-stream', json: 'application/json', wav: 'audio/wav' }[format],
    }),
  )
  const link = document.createElement('a')
  link.href = url
  link.download = filename.replace(/\.[^.]+$/, '') + '-' + budget + '.' + format
  link.click()
  setTimeout(() => URL.revokeObjectURL(url), 30000)
  menu(false)
}
let resizeFrame
const observer = new ResizeObserver(() => {
  cancelAnimationFrame(resizeFrame)
  resizeFrame = requestAnimationFrame(() => {
    draw()
    edit.draw()
  })
})
for (const id of ['waveA', 'graph', 'points', 'samples']) observer.observe($(id))
