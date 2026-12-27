import type { Row } from './api'

export const number = (n: number) => n.toLocaleString('en')

export const plural = (n: number, one: string, many = `${one}s`) => `${number(n)} ${n === 1 ? one : many}`

export function size(bytes: number): string {
  const units = ['bytes', 'KB', 'MB', 'GB', 'TB']
  let unit = 0
  while (bytes >= 1024 && unit < units.length - 1) {
    bytes /= 1024
    unit++
  }
  return `${unit === 0 || bytes >= 100 ? Math.round(bytes) : bytes.toFixed(1)} ${units[unit]}`
}

/** In the digits that JavaScript can read, whatever keyboard they are from. */
export const plainDigits = (text: string) =>
  text.normalize('NFKC').replace(/[٠-٩۰-۹]/g, (digit) => String(digit.charCodeAt(0) & 15))

export const day = (millis: number) =>
  new Date(millis).toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric' })

export const moment = (millis: number) => new Date(millis).toLocaleString('en-GB')

export const folderName = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path

/**
 * The names in a path with what is between them, as [name, between, name, …]. First those above the folder, and then the
 * folder itself, which begins with what is between them.
 */
export function folderParts(path: string): [above: string[], own: string[]] {
  const [, above = '', own = path] = /^(.*[^\\/])([\\/][^\\/]+[\\/]*)$/s.exec(path) ?? []
  const parts = (text: string) => (text ? text.split(/([\\/]+)/) : [])
  return [parts(above), parts(own)]
}

/** The folder of a file, from the opened one on. The whole path if the file was moved out of it. */
export function whereabouts({ path, name, folder }: Pick<Row, 'path' | 'name' | 'folder'>): string {
  const between = path.at(-name.length - 1)!
  const whole = path.slice(0, -name.length - 1)
  if (folder === whole) return whole || between
  const opened = folder ? whole.slice(0, -folder.length - 1) : whole
  return whole.slice(opened.lastIndexOf(between) + 1) || between
}

export const extension = (name: string) => (/[^.]\.([^.]+)$/.exec(name)?.[1] ?? '').toLowerCase()

export function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds))
  const two = (n: number) => String(n).padStart(2, '0')
  const [h, m] = [Math.floor(s / 3600), Math.floor((s % 3600) / 60)]
  return h > 0 ? `${h}:${two(m)}:${two(s % 60)}` : `${m}:${two(s % 60)}`
}
