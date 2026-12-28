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
const invoke = (name) =>
  app.driver.executeAsyncScript((name, done) => window.__TAURI_INTERNALS__.invoke(name).then(done), name)

const top = async () => {
  await app.run(() => document.querySelector('.row button[role=option]').click())
  await app.run(() =>
    document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'Home', bubbles: true }))
  )
  await app.waitForText(`1 of ${COUNT.toLocaleString('en')}`, '.position')
}
const leave = async () => {
  await app.openGrid()
  await app.key('g')
  await app.until(() => app.has('.row'), 'the list')
}
const pause = () => new Promise((done) => setTimeout(done, 2500))
const ways = {
  'without the grid, after a pause': async () => (await top(), await pause()),
  'without the grid, at once': top,
  'after the grid and a pause': async () => (await top(), await leave(), await pause()),
  'after the grid, at once': async () => (await top(), await leave())
}
for (const pinging of [false, true]) {
  await app.run((on) => (window.pinging = on), pinging)
  for (let round = 0; round < 3; round++) {
    for (const [way, prepare] of Object.entries(ways)) {
      await prepare()
      const { began, stopped, took, notes } = await app.driver.executeAsyncScript((done) => {
        const box = document.querySelector('.files')
        const top = box.getBoundingClientRect().top
        const epoch = () => performance.timeOrigin + performance.now()
        const began = epoch()
        let frames = 0
        const tick = () => {
          if (++frames < 40) return ((box.scrollTop += 300), requestAnimationFrame(tick))
          const stopped = epoch()
          const look = () => {
            const row = [...box.querySelectorAll('.row')].find(
              (e) => e.getBoundingClientRect().bottom > top + 8
            )
            const right = Math.abs(Number(row.innerText.trim().slice(0, 4)) - box.scrollTop / 44) <= 1
            const took = Math.round(epoch() - stopped)
            if (right || took > 5000) done({ began, stopped, took, notes: window.notes.splice(0) })
            else requestAnimationFrame(look)
          }
          look()
        }
        requestAnimationFrame(tick)
      })
      console.log(`${pinging ? 'with pings, ' : ''}${way}: ${took} ms`)
      const lines = [...notes, ...(await invoke('trace'))].filter(([at]) => at > began - 1500)
      if (took > (process.env.ALL ? -1 : 60))
        for (const [at, what] of lines.sort((a, b) => a[0] - b[0]))
          console.log(`    ${Math.round(at - stopped)}: ${what.replace('tag_appender::commands::', '')}`)
    }
  }
}
await app.close()
process.exit()
