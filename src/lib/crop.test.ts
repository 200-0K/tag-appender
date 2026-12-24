import { describe, expect, test } from 'vitest'
import { drag, fitted, largest, type Area, type Handle } from './crop'

const PHOTO = { width: 4000, height: 3000 }
const area = (x: number, y: number, width: number, height: number): Area => ({ x, y, width, height })

test('a new frame is as large as possible', () => {
  expect(largest(PHOTO, null)).toEqual(area(0, 0, 4000, 3000))
  expect(largest(PHOTO, 1)).toEqual(area(500, 0, 3000, 3000))
  expect(largest(PHOTO, 16 / 9)).toEqual(area(0, 375, 4000, 2250))
  expect(largest({ width: 1, height: 900 }, 16 / 9)).toEqual(area(0, 449, 1, 1))
})

describe('dragging', () => {
  const start = area(1000, 1000, 1000, 500)
  const free = (handle: Handle, dx: number, dy: number) => drag(start, handle, dx, dy, PHOTO, null)

  test('a side or a corner moves only that', () => {
    expect(free('e', 100.4, 999)).toEqual(area(1000, 1000, 1100, 500))
    expect(free('w', 100, 999)).toEqual(area(1100, 1000, 900, 500))
    expect(free('n', 999, -50)).toEqual(area(1000, 950, 1000, 550))
    expect(free('se', 10, 20)).toEqual(area(1000, 1000, 1010, 520))
    expect(free('nw', 10, 20)).toEqual(area(1010, 1020, 990, 480))
  })

  test('ends at the edge of the picture and never turns around', () => {
    expect(free('se', 9999, 9999)).toEqual(area(1000, 1000, 3000, 2000))
    expect(free('nw', -9999, -9999)).toEqual(area(0, 0, 2000, 1500))
    expect(free('e', -9999, 0)).toEqual(area(1000, 1000, 8, 500))
    expect(free('nw', 9999, 9999)).toEqual(area(1992, 1492, 8, 8))
    expect(free('move', 9999, -9999)).toEqual(area(3000, 0, 1000, 500))
    expect(free('move', -10.6, 0.4)).toEqual(area(989, 1000, 1000, 500))
  })

  test('keeps the proportions', () => {
    const square = area(500, 500, 1000, 1000)
    const by = (handle: Handle, dx: number, dy: number) => drag(square, handle, dx, dy, PHOTO, 1)
    expect(by('se', 200, 50)).toEqual(area(500, 500, 1200, 1200))
    expect(by('nw', 300, 200)).toEqual(area(700, 700, 800, 800))
    expect(by('ne', 9999, -9999)).toEqual(area(500, 0, 1500, 1500))
    expect(by('sw', -9999, 0)).toEqual(area(0, 500, 1500, 1500))
    expect(by('se', -9999, -9999)).toEqual(area(500, 500, 8, 8))
  })

  test('stays inside of any picture, whatever happens', () => {
    const handles: Handle[] = ['n', 'e', 's', 'w', 'nw', 'ne', 'se', 'sw', 'move']
    for (const of of [PHOTO, { width: 3, height: 5 }, { width: 1, height: 1 }, { width: 700, height: 2 }]) {
      for (const ratio of [null, 1, 16 / 9, 4 / 5]) {
        let now = largest(of, ratio)
        for (let n = 0; n < 200; n++) {
          const [dx, dy] = [Math.sin(n) * of.width, Math.cos(n * 7) * of.height]
          now = drag(now, handles[n % 9]!, dx, dy, of, ratio)
          expect(Object.values(now).every(Number.isInteger)).toBe(true)
          expect(now.width > 0 && now.height > 0 && now.x >= 0 && now.y >= 0).toBe(true)
          expect(now.x + now.width <= of.width && now.y + now.height <= of.height).toBe(true)
        }
      }
    }
  })
})

test('a picture is shown in the middle and never enlarged', () => {
  expect(fitted(PHOTO, { width: 800, height: 900 })).toEqual({ ...area(0, 150, 800, 600), scale: 0.2 })
  expect(fitted({ width: 20, height: 10 }, { width: 100, height: 100 })).toEqual({
    ...area(40, 45, 20, 10),
    scale: 1
  })
  // A small video fills its place.
  expect(fitted({ width: 20, height: 10 }, { width: 100, height: 100 }, true)).toEqual({
    ...area(0, 25, 100, 50),
    scale: 5
  })
})
