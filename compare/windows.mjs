// What lies over what while a video plays and a dialog opens.
import fs from 'node:fs'; import path from 'node:path'; import { execFileSync } from 'node:child_process'
import { openApp, Key, photograph } from '../e2e/app.js'
const ps = (body) => execFileSync('powershell', ['-NoProfile', '-Command', `
Add-Type -TypeDefinition 'using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class W {
  public delegate bool CB(IntPtr h, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Ri, B; }
  [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr p, CB cb, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int i);
  [DllImport("user32.dll")] public static extern IntPtr GetParent(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool RedrawWindow(IntPtr h, IntPtr r, IntPtr g, uint f);
  public static List<IntPtr> All(IntPtr p) { var l = new List<IntPtr>(); EnumChildWindows(p, (h, x) => { l.Add(h); return true; }, IntPtr.Zero); return l; }
  public static string Tell(IntPtr h) { var s = new StringBuilder(99); GetClassName(h, s, 99); R r; GetWindowRect(h, out r); uint p; GetWindowThreadProcessId(h, out p);
    return h + " in " + GetParent(h) + " " + s + " pid " + p + " shown " + IsWindowVisible(h) + " style " + GetWindowLong(h, -16).ToString("x") + " " + r.L + "," + r.T + " " + (r.Ri - r.L) + "x" + (r.B - r.T); }
}'
$main = (Get-Process tag-appender | Where-Object MainWindowHandle -ne 0).MainWindowHandle
${body}`]).toString().trim()
const list = (what) => console.log(`--- ${what}\n` + ps('[W]::Tell($main); [W]::All($main) | ForEach-Object { [W]::Tell($_) }; "foreground processes:"; Get-Process | Where-Object MainWindowHandle -ne 0 | ForEach-Object { $_.ProcessName + " " + $_.MainWindowTitle }'))
const wait = (ms) => new Promise((r) => setTimeout(r, ms))
const media = path.join(import.meta.dirname, '../e2e/media')
const files = Object.fromEntries([['a old.avi','old.avi'],['b phone.mp4','phone.mp4'],['c edit.mov','edit.mov']].map(([n,f]) => [n, fs.readFileSync(path.join(media, f))]))
const app = await openApp({ files: { ...files, 'd broken.mp4': 'nothing' } })
const surface = () => ps('[W]::All($main) | ForEach-Object { [W]::Tell($_) } | Where-Object { $_ -match " (Static|mpv) " }').split(/\r?\n/).map((l) => l.replace(/^(\d+) in (\d+) (\w+) pid \d+/, '$3 $1')).join(' | ')
const asked = () => app.run(() => window.asked.splice(0))
try {
  await app.run(() => { window.asked = []; const real = window.fetch; window.fetch = (a, o) => { if (/player|play$/.test(String(a))) window.asked.push(`${Math.round(performance.now())} ${String(a).split('/').pop()} ${typeof o?.body === 'string' ? o.body : ''}`); return real(a, o) } })
  await app.waitForText('0:03', '.controls'); await wait(1500)
  console.log('start', surface(), await asked())
  for (let i = 0; i < 24; i++) {
    await app.key(' ')
    if (i % 3 === 0) await app.until(() => app.has('.controls [title^="Play"]'), 'the pause')
    else await wait(i * 130)
    const at = await app.run(() => Math.round(performance.now()))
    await app.click('[title="Settings"]'); await app.waitForText('Auto tagging program', 'dialog'); await wait(i % 2 ? 700 : 100)
    const colours = photograph(`x-${i}`)
    console.log(i, 'at', at, 'colours', colours, surface(), JSON.stringify(await asked()))
    await app.key(Key.ESCAPE); await app.until(async () => !(await app.has('dialog')), 'the end of the dialog'); await wait(200)
  }
} finally { await app.close() }
