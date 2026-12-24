// Temporary: what happens on screen while a real mouse rests on a button of the window.
import { execFileSync } from 'node:child_process'
import { openApp, mouse, photograph } from './app.js'
import { png } from './samples.js'

/** Moves the real mouse to a spot, rests, trembles, and tells every change of colour and of the window below. */
function watch([x, y], [px, py]) {
  const script = `
    Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition 'using System; using System.Text; using System.Drawing; using System.Runtime.InteropServices; using System.Diagnostics;
      public static class W {
        [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
        [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr w, ref Point p);
        [DllImport("user32.dll")] public static extern IntPtr GetDC(IntPtr w);
        [DllImport("gdi32.dll")] public static extern uint GetPixel(IntPtr dc, int x, int y);
        [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(Point p);
        [DllImport("user32.dll")] public static extern int GetClassName(IntPtr w, StringBuilder s, int n);
        [DllImport("user32.dll")] public static extern void mouse_event(uint what, int x, int y, uint data, UIntPtr extra);
        public static string Watch(IntPtr window, int x, int y, int px, int py) {
          var p = new Point(x, y); ClientToScreen(window, ref p); var c = new Point(px, py); ClientToScreen(window, ref c);
          var dc = GetDC(IntPtr.Zero); var o = new StringBuilder(); string last = ""; var t = Stopwatch.StartNew(); int moved = 0; bool said = false;
          SetCursorPos(p.X - 3, p.Y + 90); System.Threading.Thread.Sleep(300);
          for (int i = 9; i >= 0; i--) { SetCursorPos(p.X, p.Y + i * 8); System.Threading.Thread.Sleep(12); }
          t.Restart();
          while (t.ElapsedMilliseconds < 5000) {
            if (t.ElapsedMilliseconds > 3500) { if (!said) { said = true; o.Append(" [moving]"); } moved++; mouse_event(1, moved % 2 == 0 ? 1 : -1, 0, 0, UIntPtr.Zero); }
            uint v = GetPixel(dc, c.X, c.Y); var s = new StringBuilder(80); GetClassName(WindowFromPoint(p), s, 80);
            string now = String.Format("{0:x2}{1:x2}{2:x2} {3}", v & 255, (v >> 8) & 255, (v >> 16) & 255, s);
            if (now != last) { o.Append(" | " + t.ElapsedMilliseconds + "ms " + now); last = now; }
            System.Threading.Thread.Sleep(8);
          }
          return o.ToString();
        }
      }'
    $window = (Get-Process tag-appender | Where-Object MainWindowHandle -ne 0).MainWindowHandle
    [W]::Watch($window, ${Math.round(x)}, ${Math.round(y)}, ${Math.round(px)}, ${Math.round(py)})`
  return execFileSync('powershell', ['-NoProfile', '-Command', script]).toString().trim()
}

const app = await openApp({ files: { 'a.png': png(900, 600), 'b.png': png() } })
try {
  await app.waitForFile('a.png')
  const record = () =>
    app.run(() => {
      window.seen = []
      window.stamp = performance.now()
      if (window.recording) return
      window.recording = true
      const add = (text) => window.seen.length < 60 && window.seen.push(`${Math.round(performance.now() - window.stamp)} ${text}`)
      const name = (e) => e?.closest?.('button')?.title ?? e?.localName ?? 'none'
      for (const type of ['pointerover', 'pointerout', 'pointerleave', 'pointercancel']) document.addEventListener(type, (e) => add(`${type} ${name(e.target)} -> ${name(e.relatedTarget)}`), true)
      addEventListener('blur', () => add('blur'))
      let last = ''
      const look = () => {
        const now = [...document.querySelectorAll('button:hover')].map((b) => b.title).join()
        if (now !== last) add(`hover "${(last = now)}"`)
        requestAnimationFrame(look)
      }
      look()
    })
  const all = async (what, titles) => {
    for (const title of titles) {
      const spot = await app.middle(`[title="${title}"], [data-title="${title}"]`)
      const corner = await app.run((t) => {
        const b = document.querySelector(`[title="${t}"], [data-title="${t}"]`).getBoundingClientRect()
        return [(b.left + 5) * devicePixelRatio, (b.bottom - 9) * devicePixelRatio]
      }, title)
      await record()
      const seen = watch(spot, corner)
      console.log(`\n== ${what}: ${title}\n   screen: ${seen}\n   page:   ${(await app.run(() => window.seen)).join(' | ')}`)
    }
  }
  const three = ['Close', 'Minimize', 'Settings']
  await all('as it is', three)
  photograph('hover')
  mouse(await app.middle('[title="Maximize"]'), 'click')
  await app.until(() => app.has('[title="Restore"]'), 'the large window')
  await all('large window', three)
  await app.run(() => window.__TAURI_INTERNALS__.invoke('maximize_button', { bounds: { x: 0, y: 0, width: 1, height: 1 } })).catch((e) => console.log(String(e).slice(0, 200)))
  await all('without the helper', ['Close', 'Minimize'])
  await app.run(() => document.querySelectorAll('.buttons button').forEach((b) => { b.dataset.title = b.title; b.removeAttribute('title') }))
  await all('without helper and tooltips', ['Close', 'Minimize'])
} finally {
  await app.close()
}
