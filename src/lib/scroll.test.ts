import { expect, test } from 'vitest'
import { LIMIT, missing, nearest, Scale } from './scroll'

test('a normal list is not shortened', () => {
  const s = new Scale(44_000, 900)
  expect([s.height, s.toFull(1234), s.toBar(1234), s.end]).toEqual([44_000, 1234, 1234, 43_100])
})

test('a short list does not scroll', () => expect(new Scale(100, 900).end).toBe(0))

test.each([1_000_000, 10_000_000])('every one of %i rows can be reached', (rows) => {
  const [row, view] = [44, 900]
  const s = new Scale(rows * row, view)
  expect(s.height).toBe(LIMIT)
  expect(s.toFull(0)).toBe(0)
  expect(s.toFull(LIMIT - view)).toBe(rows * row - view)
  // One pixel at the start and end of the list is one pixel of the scroll bar.
  expect(s.toFull(101) - s.toFull(100)).toBeCloseTo(1)
  expect(s.toFull(LIMIT - view) - s.toFull(LIMIT - view - 1)).toBeCloseTo(1)
  let last = -1
  for (let bar = 0; bar <= LIMIT - view; bar += 9973) {
    const full = s.toFull(bar)
    expect(full).toBeGreaterThan(last)
    expect(s.toBar(full)).toBeCloseTo(bar, 2)
    last = full
  }
})

/** A part of a list in which every row is its own place. */
const part = (first: number, length: number) => ({ first, rows: Array.from({ length }, (_, i) => first + i) })
const seen = (rows: readonly number[]) => [rows[0], rows.at(-1)]

test('shows the wanted rows, or the nearest known ones', () => {
  const known = part(100, 300)
  expect(seen(nearest(known, 200, 30, 10_000).rows)).toEqual([200, 229])
  expect(seen(nearest(known, 5000, 30, 10_000).rows)).toEqual([370, 399])
  expect(seen(nearest(known, 0, 30, 10_000).rows)).toEqual([100, 129])
  for (const from of [0, 200, 5000]) {
    const { first, rows } = nearest(known, from, 30, 10_000)
    expect(rows[0]).toBe(first)
  }
})

test('the end of the list and an empty one are no problem', () => {
  expect(seen(nearest(part(100, 50), 140, 30, 150).rows)).toEqual([140, 149])
  expect(seen(nearest(part(0, 3), 0, 30, 3).rows)).toEqual([0, 2])
  expect(nearest(part(0, 0), 0, 30, 0).rows).toEqual([])
  expect(nearest(part(0, 0), 500, 30, 1000).rows).toEqual([])
  // The folder has far fewer files now, and they are not read yet.
  expect(seen(nearest(part(4000, 400), 0, 30, 5).rows)).toEqual([4000, 4004])
  expect(nearest(part(0, 400), 0, 30, 0).rows).toEqual([])
})

test.each([3, 7, 10])('the grid keeps its lines with %i tiles in each', (across) => {
  for (const from of [0, 50 * across, 900 * across]) {
    const { first, rows } = nearest(part(100, 400), from, 6 * across, 100_000, across)
    expect(first % across).toBe(0)
    expect(rows.length).toBe(6 * across)
  }
})

test('reads on before the known rows end, and never twice the same', () => {
  const count = 100_000
  let known = part(0, 0)
  let reads = 0
  for (let from = 0; from < 20_000; from += 34) {
    const next = missing(known, from, 28, count)
    if (next) {
      known = part(...next)
      reads++
    }
    expect(missing(known, from, 28, count)).toBeNull()
    expect(nearest(known, from, 28, count).first).toBe(from)
  }
  expect(reads).toBeLessThan(20_000 / 34 / 2)
  expect(missing(part(0, 40), 0, 28, 40)).toBeNull()
  expect(missing(part(99_700, 300), 99_972, 28, count)).toBeNull()
})
