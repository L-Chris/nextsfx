import './icons.js'
import { language, t } from './i18n.js'
import catalog from './catalog.js'
import { player } from './audio.js'
import { rpcWorker } from './rpc.js'
import { waveform } from './plots.js'

const $ = (id) => document.getElementById(id)
const choice = $('choice')
const buttons = [...document.querySelectorAll('[data-side]')]
const seek = $('seek')
const render = rpcWorker()
let pairs = [],
  tracks = [],
  seq = 0,
  active = null,
  message = '载入音效…'

function status(key) {
  message = key
  $('message').textContent = t(key)
}
function error() {
  status('比较样本加载失败')
}
const audio = player((side, playing, seconds) => {
  for (const button of buttons)
    button.setAttribute('aria-pressed', playing && side === button.dataset.side)
  seek.value = seconds
  $('clock').textContent = seconds.toFixed(3) + ' s'
}, error)
audio.repeat()

function draw() {
  buttons.forEach((b, i) => waveform($('wave' + b.dataset.side), tracks[i], 1))
}
function labels() {
  pairs.forEach((p, i) => {
    choice.options[i].textContent = catalog.find((c) => c.id === p.id)[language]
  })
  status(message)
  for (const [key, size, value] of [
    ['old', active?.old, active?.before],
    ['next', active?.next, active?.after],
  ]) {
    $(key).textContent = active ? size + ' B\n' + t('拟合误差') + ' ' + value.toFixed(3) : '—'
  }
}

async function read(url) {
  const response = await fetch(url)
  if (!response.ok) throw Error('unavailable')
  return new Uint8Array(await response.arrayBuffer())
}
async function load() {
  const id = ++seq
  const pair = pairs[choice.selectedIndex]
  audio.stop()
  active = null
  tracks = []
  seek.disabled = $('stop').disabled = true
  buttons.forEach((b) => {
    b.disabled = true
  })
  $('source').textContent = $('percent').textContent = '—'
  status('载入音效…')
  labels()
  draw()
  try {
    const files = await Promise.all([
      read('./samples/' + pair.id + '.wav'),
      read('./pairs/' + pair.name + '-before.sfx'),
      read('./pairs/' + pair.name + '-after.sfx'),
    ])
    if (id !== seq) return
    const data = await Promise.all(
      files.map((bytes, i) => render({ type: i ? 'render' : 'input', bytes })),
    )
    if (id !== seq) return
    tracks = data.map((d) => d.samples)
    active = pair
    const duration = tracks[0].length / 24000
    seek.max = duration
    $('source').textContent = duration.toFixed(2) + ' s'
    const delta = 100 * (pair.after / pair.before - 1)
    $('percent').textContent = (delta > 0 ? '+' : '') + delta.toFixed(1) + '%'
    $('percent').style.color = delta <= 0 ? 'var(--green)' : '#ffbb78'
    buttons.forEach((b, i) => {
      audio.set(b.dataset.side, tracks[i])
      b.disabled = false
    })
    seek.disabled = $('stop').disabled = false
    status('点击切换版本，播放位置和增益保持一致。')
    labels()
    draw()
  } catch {
    if (id === seq) error()
  }
}

buttons.forEach((b) => {
  b.onclick = () => audio.play(b.dataset.side, true)
})
$('stop').onclick = () => audio.stop()
seek.oninput = () => audio.seek(+seek.value)
window.addEventListener('nextsfx-language', labels)
window.addEventListener('resize', draw)
choice.onchange = () => {
  history.replaceState(null, '', '#' + choice.value)
  load()
}
try {
  pairs = JSON.parse(new TextDecoder().decode(await read('./pairs/index.json')))
  for (const pair of pairs) choice.add(new Option(pair.name, pair.id))
  const requested = location.hash.slice(1)
  if (pairs.some((p) => p.id === requested)) choice.value = requested
  else history.replaceState(null, '', '#' + choice.value)
  choice.disabled = false
  await load()
} catch {
  error()
}
