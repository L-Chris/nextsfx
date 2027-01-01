import { t } from './i18n.js'
import { envelope } from './plots.js'

const $ = (id) => document.getElementById(id)
export function editor(change) {
  let patch,
    layer,
    index = 0,
    syncPitch
  const points = $('points'),
    curve = $('curve'),
    list = $('component')
  const values = () => layer?.[curve.value]
  function draw() {
    envelope(points, values(), index, curve.value === 'freq')
  }
  function syncNode() {
    const freq = curve.value === 'freq'
    $('node').max = values().length
    $('node').value = index + 1
    const field = $('value')
    field.min = freq ? 20 : 0
    field.max = freq ? 11900 : 1
    field.step = freq ? 0.1 : 0.001
    field.value = values()[index].toFixed(freq ? 1 : 3)
    $('hint').textContent = (100 * (index / (values().length - 1)) ** 2).toFixed(1) + t('% 时间点')
    draw()
  }
  function commit() {
    syncPitch?.()
    syncNode()
    change(patch)
  }
  function control(name, key, min, max, step) {
    const row = document.createElement('div')
    row.className = 'control'
    row.innerHTML = '<span></span><input type="range"><input type="number">'
    row.firstChild.textContent = t(name)
    const [slide, field] = row.querySelectorAll('input')
    const target = key === 'seed' ? patch : layer
    for (const input of [slide, field]) {
      input.setAttribute('aria-label', t(name) + t(input === slide ? '滑块' : '数值'))
      Object.assign(input, { min, max, step })
    }
    function read() {
      field.value = Number(target[key].toFixed(step >= 1 ? 0 : 3))
      slide.value = target[key]
    }
    function edit(e) {
      const value = e.target.valueAsNumber
      if (Number.isFinite(value)) {
        let next = Math.min(max, Math.max(min, value))
        if (key === 'seed') next = Math.round(next)
        if (key === 'center' && next < 20) next = next < 10 ? 0 : 20
        target[key] = next
        if (key === 'center')
          list.selectedOptions[0].textContent =
            t(next ? '带通噪声' : '白噪声') +
            ' ' +
            String(list.selectedIndex - patch.tones.length + 1).padStart(2, '0')
        change(patch)
      }
      read()
    }
    slide.oninput = field.onchange = edit
    read()
    $('controls').append(row)
  }
  function select() {
    syncPitch = null
    const j = list.selectedIndex
    layer = patch?.tones[j] ?? patch?.noises[j - patch.tones.length]
    $('controls').replaceChildren()
    if (!layer) {
      $('hint').textContent = t('拖动控制点')
      $('value').value = ''
      draw()
      return
    }
    index = 0
    curve.value = 'amp'
    curve.options[1].disabled = !layer.freq
    if (layer.freq) {
      // Use a common multiplier to move the complete pitch contour.
      const base = layer.freq[0]
      const row = document.createElement('div')
      row.className = 'control'
      row.innerHTML = `<span>${t('频率 Hz')}</span><input type="range" aria-label="${t('起始频率滑块')}"><input type="number" aria-label="${t('起始频率')}">`
      const [slide, field] = row.querySelectorAll('input')
      for (const el of [slide, field])
        Object.assign(el, { min: 20, max: 11900, step: 0.1, value: base.toFixed(1) })
      syncPitch = () => {
        const hz = layer.freq[0].toFixed(1)
        slide.value = field.value = hz
        list.selectedOptions[0].textContent =
          t('正弦波') + ' ' + String(j + 1).padStart(2, '0') + '  ·  ' + hz + ' Hz'
      }
      slide.oninput = field.onchange = (e) => {
        const value = e.target.valueAsNumber
        if (Number.isFinite(value)) {
          const hz = Math.max(20, Math.min(11900, value))
          const ratio = hz / layer.freq[0]
          layer.freq = layer.freq.map((f) => Math.min(11900, Math.max(20, f * ratio)))
          commit()
        }
        slide.value = field.value = layer.freq[0].toFixed(1)
      }
      $('controls').append(row)
      control('相位', 'phase', 0, 6.283, 0.001)
    } else {
      control('中心 Hz', 'center', 0, 11900, 1)
      control('带宽 Hz', 'bandwidth', 20, 12000, 1)
      control('种子', 'seed', 0, 4294967295, 1)
    }
    control('衰减', 'decay', 0, 100, 0.01)
    syncNode()
  }
  function move(e) {
    if ($('editor').disabled || !layer) return
    const box = points.getBoundingClientRect()
    const fraction = (p, d) => Math.max(0, Math.min(1, (p - 6) / (d - 12)))
    index = Math.round(fraction(e.clientX - box.left, box.width) * (values().length - 1))
    const y = fraction(box.bottom - e.clientY, box.height)
    values()[index] = curve.value === 'amp' ? y : 20 * 595 ** y
    commit()
  }
  points.onpointerdown = (e) => {
    if ($('editor').disabled) return
    points.setPointerCapture(e.pointerId)
    move(e)
  }
  points.onpointermove = (e) => {
    if (points.hasPointerCapture(e.pointerId)) move(e)
  }
  $('node').onchange = (e) => {
    index = Math.round(Math.max(1, Math.min(values().length, Number(e.target.value) || 1))) - 1
    syncNode()
  }
  $('value').onchange = ({ target: t }) => {
    if (Number.isFinite(t.valueAsNumber))
      values()[index] = Math.max(+t.min, Math.min(+t.max, t.valueAsNumber))
    commit()
  }
  list.onchange = select
  curve.onchange = syncNode
  return {
    draw,
    translate() {
      const selected = list.selectedIndex,
        mode = curve.value,
        point = index
      this.load(patch)
      if (!layer) return
      list.selectedIndex = selected
      select()
      curve.value = mode
      index = point
      syncNode()
    },
    load(data) {
      patch = data ? structuredClone(data) : null
      list.replaceChildren()
      patch?.tones.forEach((tone, i) =>
        list.add(
          new Option(
            `${t('正弦波')} ${String(i + 1).padStart(2, '0')}  ·  ${tone.freq[0].toFixed(1)} Hz`,
          ),
        ),
      )
      patch?.noises.forEach((n, i) =>
        list.add(new Option(`${t(n.center ? '带通噪声' : '白噪声')} ${String(i + 1).padStart(2, '0')}`)),
      )
      $('editor').disabled = !list.length
      if (!list.length) list.add(new Option(t(data ? '无声音分量' : '等待合成参数')))
      select()
    },
  }
}
