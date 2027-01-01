const paths = {
  logo: 'M2 10v4m5-9v14M12 2v20m5-15v10m5-7v4',
  shield: 'M12 2l8 3v6c0 5-3 8-8 11-5-3-8-6-8-11V5z M8.5 12l2.5 2.5 4.5-5',
  folder: 'M3 7V5a1 1 0 0 1 1-1h5l2 3h9a1 1 0 0 1 1 1v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z M3 10h18',
  upload: 'M12 16V3m-5 5 5-5 5 5M4 15v4a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-4',
  download: 'M12 3v12m-5-5 5 5 5-5M4 15v4a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-4',
  down: 'M6 9l6 6 6-6',
  play: 'M6 4L20 12 6 20z',
  pause: 'M6 5h4v14H6z M14 5h4v14h-4z',
  stop: 'M5 5h14v14H5z',
  loop: 'M3 11V9a3 3 0 0 1 3-3h14m-3-3 3 3-3 3 M21 13v2a3 3 0 0 1-3 3H4m3 3-3-3 3-3',
  tune: 'M3 6h4m4 0h10M3 12h10m4 0h4M3 18h2m4 0h12 M7 4h4v4H7z M13 10h4v4h-4z M5 16h4v4H5z',
  wave: 'M2 12h4l3-8 5 16 3-8h5',
  reset: 'M4 4v6h6M4 10a8 8 0 1 1 1 7',
  spark: 'M10 3c1 6 2 8 8 9-6 1-7 3-8 9-1-6-2-8-8-9 6-1 7-3 8-9zM19 2v6m-3-3h6',
  github:
    'M12 .8A11.4 11.4 0 0 0 8.4 23c.6.1.8-.2.8-.5v-2c-3.2.7-3.9-1.3-3.9-1.3-.5-1.3-1.3-1.7-1.3-1.7-1-.7.1-.7.1-.7 1.1.1 1.8 1.2 1.8 1.2 1 1.8 2.7 1.3 3.4 1 .1-.8.4-1.3.7-1.6-2.6-.3-5.3-1.3-5.3-5.7 0-1.3.5-2.3 1.2-3.1-.1-.3-.5-1.5.1-3.1 0 0 1-.3 3.2 1.2a11 11 0 0 1 5.7 0C17.1 5.2 18 5.5 18 5.5c.6 1.6.2 2.8.1 3.1.8.8 1.2 1.8 1.2 3.1 0 4.4-2.7 5.4-5.3 5.7.5.4.8 1.1.8 2.2v2.9c0 .3.2.6.8.5A11.4 11.4 0 0 0 12 .8z',
}
export function icon(name) {
  const filled = ['play', 'pause', 'stop', 'github'].includes(name)
  return `<svg aria-hidden="true" viewBox="0 0 24 24" fill="${filled ? 'currentColor' : 'none'}" stroke="${filled ? 'none' : 'currentColor'}" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round"><path d="${paths[name]}"/></svg>`
}
document.querySelectorAll('i[data-icon]').forEach((el) => (el.innerHTML = icon(el.dataset.icon)))
