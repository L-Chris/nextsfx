// All sources are mono, 24 kHz and pre-rendered. Replacement and A/B
// switching share a playback position; no DSP runs on the audio thread.
export function player(update, notify) {
  let context,
    node,
    start = 0,
    offset = 0,
    loop = false,
    side = 'A',
    frame
  const buffers = { A: null, B: null }
  function position() {
    if (!node) return offset
    const elapsed = Math.max(0, context.currentTime - start)
    return loop ? elapsed % node.buffer.duration : Math.min(elapsed, node.buffer.duration)
  }
  function refresh() {
    cancelAnimationFrame(frame)
    update(side, Boolean(node), position(), loop)
    if (node) frame = requestAnimationFrame(refresh)
  }
  function stop(reset = true) {
    offset = reset ? 0 : position()
    if (node) {
      node.onended = null
      node.stop()
      node.disconnect()
      node = null
    }
    refresh()
  }
  function play(which = side, toggle = false, at) {
    if (!buffers[which]) return
    if (toggle && node && side === which) return stop(false)
    stop(false)
    side = which
    try {
      context ??= new AudioContext()
      if (context.state !== 'running') context.resume().catch(notify)
      const pcm = buffers[side]
      const buffer = context.createBuffer(1, pcm.length, 24000)
      buffer.copyToChannel(pcm, 0)
      offset = at ?? offset
      if (offset >= buffer.duration) offset = 0
      node = context.createBufferSource()
      node.buffer = buffer
      node.loop = loop
      node.connect(context.destination)
      node.onended = () => {
        node.disconnect()
        node = null
        stop()
      }
      node.start(0, offset)
      start = context.currentTime - offset
      refresh()
    } catch (e) {
      node = null
      notify(e)
      refresh()
    }
  }
  return {
    play,
    stop,
    swap() {
      play(side === 'A' ? 'B' : 'A')
    },
    repeat() {
      const t = position()
      loop = !loop
      if (node) {
        node.loop = loop
        start = context.currentTime - t
      }
      refresh()
    },
    seek(t) {
      if (node) play(side, false, t)
      else {
        offset = t
        refresh()
      }
    },
    set(which, pcm) {
      buffers[which] = pcm
      if (side === which && node) {
        if (pcm) play(which)
        else stop()
      }
      if (!buffers[side]) side = which === 'A' ? 'B' : 'A'
      refresh()
    },
  }
}
