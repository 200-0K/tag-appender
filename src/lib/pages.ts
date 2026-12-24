/** Page numbers as people write them, such as `2-4, 7`. */

/** Everything that can be understood is taken, in the digits of any keyboard. */
export function readPages(text: string, count: number): number[] {
  const plain = text.normalize('NFKC').replace(/[٠-٩۰-۹]/g, (digit) => String(digit.charCodeAt(0) & 15))
  const found = new Set<number>()
  for (const [, from, dash, to] of plain.matchAll(/(\d+)\s*([-–—~]\s*(\d+)?)?/g)) {
    // `5-` goes to the end.
    const ends = [Number(from), to ? Number(to) : dash ? Math.max(count, Number(from)) : Number(from)]
    const last = Math.min(count, Math.max(...ends))
    for (let page = Math.max(1, Math.min(...ends)); page <= last; page++) found.add(page)
  }
  return [...found].sort((a, b) => a - b)
}

/** `pages` go up. */
export function writePages(pages: readonly number[]): string {
  const runs: [number, number][] = []
  for (const page of pages) {
    const run = runs.at(-1)
    if (run && run[1] === page - 1) run[1] = page
    else runs.push([page, page])
  }
  return runs.map(([from, to]) => (from === to ? `${from}` : `${from}-${to}`)).join(', ')
}

/** For the name of a file, where a long list would be hard to read. */
export function pagesName(pages: readonly number[]): string {
  const list = writePages(pages)
  if (pages.length === 1) return `page ${list}`
  return list.split(',').length > 4 ? `${pages.length} pages` : `pages ${list}`
}

/** In inches. Pages that say they are larger are mostly scans, whose pixels would only be blown up. */
const LONGEST = 25

/** How much a page, whose size is in points, is enlarged to get this many pixels for each inch. */
export const scaleOf = (width: number, height: number, dpi: number) =>
  Math.min(1 / 72, LONGEST / Math.max(width, height)) * dpi
