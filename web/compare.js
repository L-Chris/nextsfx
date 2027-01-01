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
let ids = [],
  tracks = [],
  seq = 0,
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
  ids.forEach((id, i) => {
    choice.options[i].textContent = catalog.find((c) => c.id === id)[language]
  })
  status(message)
}

async function read(url) {
  const response = await fetch(url)
  if (!response.ok) throw Error('unavailable')
  return new Uint8Array(await response.arrayBuffer())
}
async function load() {
  const id = ++seq
  const key = choice.value
  audio.stop()
  tracks = []
  seek.disabled = $('stop').disabled = true
  buttons.forEach((b) => {
    b.disabled = true
  })
  for (const name of ['source', 'synth', 'ratio', 'error']) $(name).textContent = '—'
  status('载入音效…')
  draw()
  try {
    const [wav, patch] = await Promise.all([
      read('./samples/' + key + '.wav'),
      read('./patches/' + key + '.sfx'),
    ])
    if (id !== seq) return
    const input = await render({ type: 'input', bytes: wav })
    if (id !== seq) return
    const output = await render({ bytes: patch, reference: input.samples })
    if (id !== seq) return
    tracks = [input.samples, output.samples]
    const duration = input.samples.length / 24000
    seek.max = duration
    $('source').textContent = duration.toFixed(2) + ' s\n' + (wav.length / 1024).toFixed(1) + ' KB'
    $('synth').textContent = patch.length + ' B'
    $('ratio').textContent = (wav.length / patch.length).toFixed(1) + '×'
    $('error').textContent = output.error.toFixed(4)
    buttons.forEach((b, i) => {
      audio.set(b.dataset.side, tracks[i])
      b.disabled = false
    })
    seek.disabled = $('stop').disabled = false
    status('点击切换原声和合成，播放位置和增益保持一致。')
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
window.addEventListener('resfx-language', labels)
window.addEventListener('resize', draw)
choice.onchange = () => {
  history.replaceState(null, '', '#' + choice.value)
  load()
}
try {
  ids = JSON.parse(new TextDecoder().decode(await read('./patches/index.json')))
  for (const id of ids) choice.add(new Option(id, id))
  labels()
  const requested = location.hash.slice(1)
  if (ids.includes(requested)) choice.value = requested
  else history.replaceState(null, '', '#' + choice.value)
  choice.disabled = false
  await load()
} catch {
  error()
}
