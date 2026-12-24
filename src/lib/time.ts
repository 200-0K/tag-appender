/** Times in video and sound. */

const two = (n: number) => String(n).padStart(2, '0')

/** `4.25` -> `0:04.25`. There is always one digit after the point, and more only where they say something. */
export function exact(seconds: number, digits = 2): string {
  const all = Math.round(Math.max(0, seconds) * 10 ** digits)
  const whole = Math.floor(all / 10 ** digits)
  const rest = String(all % 10 ** digits)
    .padStart(digits, '0')
    .replace(/(?<=.)0+$/, '')
  const [h, m, s] = [Math.floor(whole / 3600), Math.floor((whole % 3600) / 60), whole % 60]
  return `${h > 0 ? `${h}:${two(m)}` : m}:${two(s)}.${rest}`
}

/** Understands `1:02:03.5`, `2:03`, `7,5` and the digits of any keyboard. */
export function readTime(text: string): number | null {
  const plain = text
    .normalize('NFKC')
    .replace(/[٠-٩۰-۹]/g, (digit) => String(digit.charCodeAt(0) & 15))
    .replace(/[,٫]/g, '.')
    .trim()
  if (!/^(\d+:){0,2}\d+(\.\d*)?$/.test(plain)) return null
  return plain.split(':').reduce((sum, part) => sum * 60 + Number(part), 0)
}

/** For the name of a picture, where a colon is not allowed: `0m07.5s`. */
export function timeName(seconds: number): string {
  const [whole, rest] = (Math.floor(Math.max(0, seconds) * 10) / 10).toFixed(1).split('.')
  const s = Number(whole)
  const [h, m] = [Math.floor(s / 3600), Math.floor((s % 3600) / 60)]
  return `${h > 0 ? `${h}h${two(m)}` : m}m${two(s % 60)}.${rest}s`
}

/** How loud each of `count` bars is, from 0 to 1. The loudest one always fills the timeline. */
export function bars(levels: readonly number[], parts: number, count: number): number[] {
  const loudest = Math.max(...levels, 1)
  return Array.from({ length: count }, (_, at) => {
    const from = Math.floor((at * parts) / count)
    const to = Math.max(from + 1, Math.floor(((at + 1) * parts) / count))
    return Math.max(0, ...levels.slice(from, to)) / loudest
  })
}
