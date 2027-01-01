import './icons.js'
import { language, t } from './i18n.js'
import catalog from './catalog.js'
import { player } from './audio.js'
import { waveform } from './plots.js'

const $ = (id) => document.getElementById(id)
const choice = $('choice')
const seek = $('seek')
const play = [$('js'), $('rust')]
const rows = document.querySelector('tbody')
const names = new Map(catalog.map((item) => [item.id, item]))
let pairs = [],
  results = [],
  custom,
  job,
  pcm
let message = '载入音效…'

function status(key) {
  message = key
  $('message').textContent = t(key)
}
const audio = player(
  (side, playing, seconds) => {
    for (const button of play)
      button.setAttribute('aria-pressed', playing && button.dataset.side === side)
    seek.value = seconds
    $('clock').textContent = seconds.toFixed(3) + ' s'
  },
  () => status('无法播放音频'),
)
audio.repeat()
for (const button of play) button.onclick = () => audio.play(button.dataset.side, true)
$('stop').onclick = () => audio.stop()
seek.oninput = () => audio.seek(+seek.value)
const draw = () => waveform($('waveA'), pcm, 1)
window.addEventListener('resize', draw)

function table() {
  const cells = document.querySelectorAll('tfoot td')
  const totals = [0, 0, 0]
  rows.replaceChildren()
  for (const { id, seconds, js, rust } of results) {
    const row = rows.insertRow()
    row.insertCell().textContent = names.get(id)[language]
    ;[seconds, js, rust].forEach((v, i) => {
      totals[i] += v
      row.insertCell().textContent = v.toFixed(2) + (i ? '' : ' s')
    })
  }
  cells.forEach((cell, i) => {
    cell.textContent = totals[i].toFixed(2) + (i ? '' : ' s')
  })
  $('results').hidden = !results.length
}

function labels() {
  for (const option of choice.options) {
    option.textContent = names.get(option.value)?.[language] ?? custom?.name
  }
  $('run').textContent = t(job?.batch ? '停止测速' : '批量测速')
  status(message)
  table()
}
window.addEventListener('nextsfx-language', labels)

function metrics(result) {
  for (const name of ['js', 'rust']) {
    $(name + 'Ms').textContent = result ? result[name].toFixed(2) + ' ms' : '—'
    $(name + 'Bar').style.width = result
      ? (100 * result[name]) / Math.max(result.js, result.rust, 0.001) + '%'
      : '0%'
  }
  $('peak').textContent = !result ? '—' : result.peak === 0 ? '0' : result.peak.toExponential(2)
}

async function read(item) {
  if (item === custom) {
    if (item.size > 4096) throw Error('File too large')
    return new Uint8Array(await item.arrayBuffer())
  }
  const response = await fetch('./pairs/' + item.name + '-after.sfx')
  if (!response.ok) throw Error('Download failed')
  return new Uint8Array(await response.arrayBuffer())
}

function closeJob() {
  job?.worker.terminate()
  job = null
  $('run').disabled = !pairs.length
  $('run').textContent = t('批量测速')
  $('again').disabled = !choice.value
  $('batchProgress').hidden = true
}

function run(batch = false) {
  closeJob()
  audio.stop()
  const items = batch ? pairs : [pairs.find((item) => item.id === choice.value) ?? custom]
  if (!items[0]) return
  if (batch) {
    results = []
    table()
    $('batchProgress').value = 0
    $('batchProgress').hidden = false
  } else {
    pcm = null
    draw()
    metrics(null)
    $('info').textContent = '—'
    seek.disabled = $('stop').disabled = true
    for (const button of play) {
      button.disabled = true
      audio.set(button.dataset.side, null)
    }
  }
  const worker = new Worker('./player-worker.js', { type: 'module' })
  const current = { worker, batch }
  job = current
  $('again').disabled = true
  $('run').disabled = !batch
  $('run').textContent = t(batch ? '停止测速' : '批量测速')
  status('正在测速…')
  let index = 0,
    bytes
  function fail() {
    if (job !== current) return
    status(!batch && pcm ? 'Rust 不可用，仍可试听 JS' : '测速失败，请检查 SFX2 文件')
    closeJob()
  }
  async function next() {
    try {
      bytes = await read(items[index])
      if (job === current) worker.postMessage({ bytes, preview: !batch })
    } catch {
      fail()
    }
  }
  worker.onerror = fail
  worker.onmessage = ({ data }) => {
    if (current !== job) return
    if (data.error) return fail()
    if (data.side) {
      if (batch) return
      audio.set(data.side, data.pcm)
      $(data.side === 'A' ? 'js' : 'rust').disabled = false
      if (data.side === 'A') {
        pcm = data.pcm
        seek.disabled = $('stop').disabled = false
        seek.max = pcm.length / 24000
        $('info').textContent = bytes.length + ' B · ' + (+seek.max).toFixed(3) + ' s'
        draw()
      }
      return
    }
    if (batch) {
      results.push({ id: items[index].id, seconds: data.samples / 24000, ...data.result })
      table()
      $('batchProgress').value = ++index
      if (index < items.length) return next()
      status('批量测速完成')
    } else {
      metrics(data.result)
      status(data.result.peak === 0 ? '逐采样完全一致' : '测速完成')
    }
    closeJob()
  }
  next()
}
$('run').onclick = () => {
  if (!job?.batch) return run(true)
  closeJob()
  status('已停止')
}
$('again').onclick = () => run()
choice.onchange = () => {
  history.replaceState(null, '', choice.value === 'file' ? './player.html' : '#' + choice.value)
  run()
}
$('upload').onclick = () => $('file').click()
$('file').onchange = () => {
  const file = $('file').files[0]
  if (!file) return
  $('file').value = ''
  custom = file
  choice.querySelector('[value="file"]')?.remove()
  choice.add(new Option(file.name, 'file'))
  choice.value = 'file'
  choice.onchange()
}
try {
  const response = await fetch('./pairs/index.json')
  if (!response.ok) throw Error('Download failed')
  pairs = await response.json()
  for (const item of pairs) choice.add(new Option(names.get(item.id)[language], item.id))
  const id = location.hash.slice(1)
  if (!custom && pairs.some((item) => item.id === id)) choice.value = id
  choice.disabled = false
  if (!custom) run()
  else if (!job) closeJob()
} catch {
  status('比较样本加载失败')
}
