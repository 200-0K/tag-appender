import { execFileSync } from 'node:child_process'

/**
 * Memory of a program and every process it started, in MB, by process name. On Windows this is what only they
 * use. On Linux it is their share of all memory (PSS), and web views count although the app is not their parent.
 */
export function memory(program) {
  const parts = {}
  for (const { name, mb } of process.platform === 'win32' ? onWindows(program) : onLinux(program)) {
    parts[name] = (parts[name] ?? 0) + mb
  }
  const all = Object.entries(parts).map(([name, mb]) => [name, Math.round(mb)])
  return { ...Object.fromEntries(all), total: all.reduce((sum, [, mb]) => sum + mb, 0) }
}

function onWindows(program) {
  const script =
    'Get-CimInstance Win32_Process | ForEach-Object { "$($_.ProcessId)`t$($_.ParentProcessId)`t$($_.PrivatePageCount)`t$($_.Name)`t$($_.CommandLine)" }'
  const list = execFileSync('powershell', ['-NoProfile', '-Command', script])
    .toString()
    .split(/\r?\n/)
    .filter((line) => /^\d+\t/.test(line))
    .map((line) => line.split('\t'))
  // The process that started a web view is often gone, but the web view knows its app.
  const belongs = ([, , , name, command]) =>
    name === program || (name === 'msedgewebview2.exe' && command.includes(`--webview-exe-name=${program}`))
  const mine = new Set(list.filter(belongs).map((p) => p[0]))
  for (let before = 0; before < mine.size;) {
    before = mine.size
    for (const [id, parent] of list) if (mine.has(parent)) mine.add(id)
  }
  return list.filter((p) => mine.has(p[0])).map((p) => ({ name: p[3], mb: p[2] / 2 ** 20 }))
}

function onLinux(program) {
  const name = program.slice(0, 15)
  return execFileSync('ps', ['-eo', 'pid,stat,comm'])
    .toString()
    .split('\n')
    .map((line) => line.match(/^\s*(\d+) ([^Z\s]\S*)\s+(.*)$/))
    .filter((p) => p && (p[3] === name || /^WebKit/.test(p[3])))
    .map((p) => {
      const about = execFileSync('cat', [`/proc/${p[1]}/smaps_rollup`]).toString()
      return { name: p[3], mb: about.match(/^Pss:\s+(\d+)/m)[1] / 1024 }
    })
}
