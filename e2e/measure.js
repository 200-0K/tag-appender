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
const open = {
  'the sort menu': () => app.click('[title^="Sort"]'),
  'the menu of a file': async () =>
    app.clickOn((await app.driver.findElements({ css: '.row' }))[2], { right: true }),
  settings: () => app.click('[title="Settings"]')
}
const steps = {}
await invoke('pointer', { x: 1022, y: 766 })
for (let round = 0; round < Number(process.env.ROUNDS ?? 8); round++) {
  for (const [what, show] of Object.entries(open)) {
    for (const [step, act] of [
      ['opening', show],
      ['closing', () => app.key('\uE00C')]
    ]) {
      await new Promise((done) => setTimeout(done, 700))
      await invoke('trace')
      const began = Date.now()
      await act()
      // How long the app takes to answer right after it.
      const answer = await app.driver.executeAsyncScript((done) => {
        const start = performance.now()
        window.__TAURI_INTERNALS__
          .invoke('has_file', { path: 'x' })
          .then(() => done(Math.round(performance.now() - start)))
      })
      await new Promise((done) => setTimeout(done, 700))
      const lines = (await invoke('trace')).filter(([at]) => at >= began - 20)
      const held = lines.map(([, line]) => Number(/^main thread took (\d+)/.exec(line)?.[1] ?? 0))
      const moved = lines.filter(([, line]) =>
        /^WINDOW (moved|created|destroyed): Chrome_WidgetWin_0 of app/.test(line)
      ).length
      ;(steps[`${step} ${what}`] ??= []).push([answer, Math.max(0, ...held), moved])
    }
  }
}
for (const [step, times] of Object.entries(steps))
  console.log(
    `RESULT ${step}: answer after ${times.map((t) => t[0]).join(' ')} | thread held for ${times.map((t) => t[1]).join(' ')} | windows changed ${times.map((t) => t[2]).join(' ')}`
  )
await app.close()
process.exit()
