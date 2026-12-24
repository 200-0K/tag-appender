import { describe, expect, test } from 'vitest'
import { squares } from './closeup'

describe('the squares of a large picture', () => {
  const picture = { width: 5000, height: 3000 }

  test('cover what is in view and a little more, from the middle outwards', () => {
    const found = squares({ x: 2100, y: 1100, width: 800, height: 600 }, picture)
    expect(found[0]).toEqual([2048, 1024])
    expect(found.length).toBe(4 * 4)
    expect(found).toContainEqual([1536, 512])
    expect(found).toContainEqual([3072, 2048])
  })

  test('end with the picture', () => {
    const found = squares({ x: 4200, y: 2400, width: 800, height: 600 }, picture)
    expect(Math.max(...found.map(([x]) => x))).toBe(4608)
    expect(Math.max(...found.map(([, y]) => y))).toBe(2560)
    // A picture that is smaller than the view lies in the middle of it.
    expect(squares({ x: -100, y: -50, width: 800, height: 600 }, { width: 600, height: 500 })).toEqual([
      [0, 0],
      [512, 0]
    ])
  })
})
