import { expect, test } from 'vitest'
import { hint, longest, newName, placeName, ratio, shares, sized, usualFormat } from './exporting'

test('photos are saved as JPG, others keep every pixel', () => {
  expect(usualFormat('photo')).toBe('jpg')
  expect((['plain', 'drawing', 'animation', 'layers'] as const).map(usualFormat)).toEqual(
    Array(4).fill('png')
  )
})

test('a shape has proportions, or none', () => {
  expect(['whole', 'free', '1:1', '16:9', '4:5'].map((s) => ratio(s as '1:1'))).toEqual([
    null,
    null,
    1,
    16 / 9,
    0.8
  ])
})

test('sizes', () => {
  expect(longest(4032, 3024, 1)).toBe(null)
  expect(longest(4032, 3024, 1 / 2)).toBe(2016)
  expect(sized(4032, 3024, null)).toEqual([4032, 3024])
  expect(sized(4032, 3024, 2016)).toEqual([2016, 1512])
  expect(sized(3000, 1, 750)).toEqual([750, 1])
  expect(longest(1, 1, 1 / 4)).toBe(1)
  expect(shares('drawing').at(-1)).toEqual([16, '16 times'])
  expect(shares('photo').map(([share]) => share)).toEqual([1, 0.5, 0.25])
})

test('names', () => {
  expect(newName('夏の夜.psd', '6 layers', 'beside')).toBe('夏の夜 - 6 layers')
  expect(newName('v1.5.png', '', 'beside')).toBe('v1.5 - copy')
  expect(newName('v1.5.png', '', 'exports')).toBe('v1.5')
  expect(newName('.hidden', '', { at: '/b' })).toBe('.hidden')
  expect(placeName({ at: 'D:\\صور\\Best of 2026\\' })).toBe('Best of 2026')
})

test('says what gets lost', () => {
  expect(hint('layers', 'jpg')).toBe('Empty areas turn white in a JPG.')
  expect(hint('photo', 'jpg')).toBe('')
  expect(hint('animation', 'webp')).toBe('Only the first picture, without movement.')
})
