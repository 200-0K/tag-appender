import { expect, test } from 'vitest'
import { placed } from './svg'

test('what is taken from a drawing, and its size', () => {
  const cut = { area: null, longest: null }
  expect(placed(cut, 24, 12)).toEqual({ from: [0, 0, 24, 12], size: [24, 12] })
  expect(placed({ ...cut, longest: 96 }, 24, 12).size).toEqual([96, 48])
  expect(placed({ ...cut, limit: 1080 }, 24, 12).size).toEqual([24, 12])
  expect(placed({ ...cut, limit: 12 }, 24, 12).size).toEqual([12, 6])
  // The size on screen can be another one than here.
  const area = { at: [10, 0], size: [20, 20], of: [40, 20] } as const
  expect(placed({ area: area as never, longest: 100 }, 80, 40)).toEqual({
    from: [20, 0, 40, 40],
    size: [100, 100]
  })
})
