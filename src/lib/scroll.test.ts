import { expect, test } from 'vitest'
import { LIMIT, Scale } from './scroll'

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
