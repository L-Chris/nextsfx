export const worker = () =>
  new Worker(new URL('./engine-worker.js', import.meta.url), { type: 'module' })

export function rpcWorker() {
  const w = worker(),
    pending = new Map()
  let serial = 0
  w.onmessage = ({ data }) => {
    const receiver = pending.get(data.id)
    pending.delete(data.id)
    if (data.failure) receiver.reject(data.failure)
    else receiver.resolve(data)
  }
  w.onerror = () => {
    pending.forEach((p) => p.reject('无法加载音频引擎，请刷新重试'))
    pending.clear()
  }
  return (data) =>
    new Promise((resolve, reject) => {
      const id = ++serial
      pending.set(id, { resolve, reject })
      w.postMessage({ ...data, id })
    })
}
