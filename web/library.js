import catalog from './catalog.js'
import { language, t } from './i18n.js'

const el = (id) => document.getElementById(id)
const samples = el('samples'),
  group = el('group'),
  search = el('search')
const banks = ['examples', 'archmage']
const entries = new Map(catalog.map((item) => [item.id, item]))
let bank = 'examples',
  active
const isGame = (item) => item.id.startsWith('archmage/')
export const label = (id) => entries.get(id)?.[language]

export function selectSample(id) {
  active = id
  for (const b of samples.querySelectorAll('button')) b.setAttribute('aria-pressed', b.dataset.id === id)
}

function thumbnail(peaks) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
  svg.setAttribute('viewBox', '0 0 36 28')
  svg.setAttribute('aria-hidden', 'true')
  const bars = document.createElementNS(svg.namespaceURI, 'path')
  bars.setAttribute(
    'd',
    peaks
      .map((p, i) => {
        const h = Math.max(1, 13 * Math.sqrt(p / 100))
        return 'M' + (i * 3 + 1.5) + ' ' + (14 - h) + 'v' + 2 * h
      })
      .join(''),
  )
  svg.append(bars)
  return svg
}

export function library(open) {
  const categories = new Map(catalog.filter(isGame).map((item) => [item.group[1], item.group[0]]))
  function refresh() {
    const category = group.value
    group.replaceChildren(new Option(t('全部分类'), ''))
    for (const [en, zh] of categories) group.add(new Option(language === 'zh' ? zh : en, en))
    group.value = category
    show()
  }
  function show() {
    const game = bank === 'archmage'
    group.disabled = !game
    const query = search.value.trim().toLowerCase()
    const items = catalog.filter(
      (item) =>
        isGame(item) === game &&
        (!group.value || item.group[1] === group.value) &&
        [item.en, item.zh, item.id.split('/').at(-1) + '.wav'].some((v) =>
          v.toLowerCase().includes(query),
        ),
    )
    samples.replaceChildren()
    for (const item of items) {
      const b = document.createElement('button')
      b.className = 'sample'
      b.dataset.id = item.id
      const name = document.createElement('span')
      name.textContent = item[language]
      b.title = name.textContent + ' · ' + item.id.split('/').at(-1) + '.wav'
      const duration = document.createElement('span')
      duration.className = 'duration'
      duration.textContent = item.seconds.toFixed(2) + 's'
      b.append(thumbnail(item.peaks), name, duration)
      b.onclick = () => open(item.id)
      samples.append(b)
    }
    if (!items.length) {
      const empty = document.createElement('p')
      empty.textContent = t('没有匹配的音效')
      samples.append(empty)
    }
    selectSample(active)
  }
  for (const key of banks) {
    const button = el(key)
    button.querySelector('small').textContent = catalog.filter(
      (item) => isGame(item) === (key === 'archmage'),
    ).length
    button.onclick = () => {
      bank = key
      banks.forEach((id) => el(id).setAttribute('aria-pressed', key === id))
      group.value = search.value = ''
      show()
      samples.scrollTo(0, 0)
    }
  }
  search.oninput = group.onchange = () => {
    show()
    samples.scrollTo(0, 0)
  }
  window.addEventListener('nextsfx-language', refresh)
  refresh()
  open('laser')
}
