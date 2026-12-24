import { expect, test } from 'vitest'
import { hint, longest, newName, placeName, ratio, shares, sized, usualFormat } from './exporting'

test('photos are saved as JPG, others keep every pixel', () => {
  expect(['a.JPG', 'a.heic', 'a.nef', 'a.CR3', 'a.nrw'].map(usualFormat)).toEqual(Array(5).fill('jpg'))
  expect(['a.psd', 'a.png', 'a.svg', 'a.webp', 'jpg'].map(usualFormat)).toEqual(Array(5).fill('png'))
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
  expect(shares('a.svg').at(-1)).toEqual([16, '16 times'])
  expect(shares('a.jpg').map(([share]) => share)).toEqual([1, 0.5, 0.25])
})

test('names', () => {
  expect(newName('夏の夜.psd', '6 layers', 'beside')).toBe('夏の夜 - 6 layers')
  expect(newName('v1.5.png', '', 'beside')).toBe('v1.5 - copy')
  expect(newName('v1.5.png', '', 'exports')).toBe('v1.5')
  expect(newName('.hidden', '', { at: '/b' })).toBe('.hidden')
  expect(placeName({ at: 'D:\\صور\\Best of 2026\\' })).toBe('Best of 2026')
})

test('says what gets lost', () => {
  expect(hint('a.psd', 'jpg')).toBe('Empty areas turn white in a JPG.')
  expect(hint('a.jpg', 'jpg')).toBe('')
  expect(hint('a.gif', 'webp')).toBe('Only the first picture, without movement.')
})
