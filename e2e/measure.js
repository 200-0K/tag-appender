// Temporary: finds out why files sometimes come late after scrolling on Windows.
import { openApp } from './app.js'

const COUNT = 4000
const app = await openApp({
  files: Object.fromEntries(
    Array.from({ length: COUNT }, (_, i) => [`${String(i).padStart(4, '0')} été.bin`, 'x'])
  )
})
await app.waitForText(`1 of ${COUNT.toLocaleString('en')}`, '.position')
console.log(await app.run(() => navigator.userAgent))
await app.run(() => {
  const epoch = () => performance.timeOrigin + performance.now()
  const real = window.fetch
  window.notes = []
  window.fetch = (address, ...rest) => {
    const start = epoch()
    const answer = real(address, ...rest)
    const name = String(address).split('/').pop()
    if (name !== 'trace')
      answer.finally(() =>
        window.notes.push([start, `ASKED ${name}, answered after ${Math.round(epoch() - start)}`])
      )
    return answer
  }
  const ping = (name, ask) => async () => {
    for (;;) {
      if (window.pinging) {
        const start = epoch()
        await ask().catch(() => {})
        if (epoch() - start > 50)
          window.notes.push([start, `PING ${name} took ${Math.round(epoch() - start)}`])
      }
      await new Promise((done) => setTimeout(done, 25))
    }
  }
  ping('page itself', () => new Promise((done) => setTimeout(done)))()
  ping('data', () => real('data:,x').then((r) => r.text()))()
  ping('asset', () => real(`/index.html?${Math.random()}`, { cache: 'no-store' }).then((r) => r.text()))()
})
const invoke = (name, args) =>
  app.driver.executeAsyncScript(
    (name, args, done) => window.__TAURI_INTERNALS__.invoke(name, args).then(done),
    name,
    args ?? {}
  )
const labels = (on) =>
  app.run((on) => {
    window.watch ??= new MutationObserver(window.strip)
    window.watch.disconnect()
    if (on) window.restore()
    else {
      window.strip()
      window.watch.observe(document.body, { subtree: true, childList: true, attributeFilter: ['title'] })
    }
  }, on)
await app.run(() => {
  window.strip = () =>
    document.querySelectorAll('[title]').forEach((e) => {
      e.dataset.label = e.title
      e.removeAttribute('title')
    })
  window.restore = () =>
    document.querySelectorAll('[data-label]').forEach((e) => {
      e.title = e.dataset.label
      delete e.dataset.label
    })
})

const once = async () => {
  await app.run(() => document.querySelector('.row button[role=option]').click())
  await app.run(() =>
    document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'Home', bubbles: true }))
  )
  await app.waitForText(`1 of ${COUNT.toLocaleString('en')}`, '.position')
  await app.openGrid()
  await app.key('g')
  await app.until(() => app.has('.row'), 'the list')
  const result = await app.driver.executeAsyncScript((done) => {
    const box = document.querySelector('.files')
    const top = box.getBoundingClientRect().top
    const epoch = () => performance.timeOrigin + performance.now()
    const began = epoch()
    let frames = 0
    const tick = () => {
      if (++frames < 40) return ((box.scrollTop += 300), requestAnimationFrame(tick))
      const stopped = epoch()
      const look = () => {
        const row = [...box.querySelectorAll('.row')].find((e) => e.getBoundingClientRect().bottom > top + 8)
        const right = Math.abs(Number(row.innerText.trim().slice(0, 4)) - box.scrollTop / 44) <= 1
        const took = Math.round(epoch() - stopped)
        if (right || took > 5000) done({ began, stopped, took, notes: window.notes.splice(0) })
        else requestAnimationFrame(look)
      }
      look()
    }
    requestAnimationFrame(tick)
  })
  // The end of what still holds the thread belongs to it.
  await new Promise((done) => setTimeout(done, 1500))
  return { ...result, notes: [...result.notes, ...(await invoke('trace'))] }
}
const ways = {
  'pointer over the window': async () => (await labels(true), await invoke('pointer', { x: 512, y: 384 })),
  'pointer outside of it': async () => (await labels(true), await invoke('pointer', { x: 1022, y: 766 })),
  'pointer over it, without labels': async () => (
    await labels(false),
    await invoke('pointer', { x: 512, y: 384 })
  )
}
const all = Object.fromEntries(Object.keys(ways).map((way) => [way, []]))
let shown = 0
for (let round = 0; round < Number(process.env.ROUNDS ?? 8); round++) {
  // The other way round every time, so that none is always after the same one.
  const order = Object.entries(ways)
  for (const [way, prepare] of round % 2 ? order.reverse() : order) {
    await prepare()
    await new Promise((done) => setTimeout(done, 1500))
    await invoke('trace')
    const { began, stopped, took, notes } = await once()
    const lines = notes.filter(([at]) => at > began - 900 && at < stopped + 1500)
    const held = lines.map(([, what]) => Number(/^main thread took (\d+)/.exec(what)?.[1] ?? 0))
    all[way].push([took, Math.max(0, ...held)])
    if (Math.max(...held) > 100 && shown++ < 9) {
      console.log(`== ${way}: files ${took} ms late, thread held ${Math.max(...held)} ms`)
      for (const [at, what] of lines.sort((a, b) => a[0] - b[0]))
        if (!/ came$| runs, /.test(what)) console.log(`    ${Math.round(at - stopped)}: ${what}`)
    }
  }
}
for (const [way, times] of Object.entries(all))
  console.log(
    `RESULT ${way}: files late by ${times.map((t) => t[0]).join(' ')} | thread held for ${times.map((t) => t[1]).join(' ')}`
  )
await labels(true)
await app.close()
process.exit()
