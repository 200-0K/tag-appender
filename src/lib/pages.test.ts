import { expect, test } from 'vitest'
import { pagesName, readPages, scaleOf, writePages } from './pages'

test('reads page numbers in any way they are written', () => {
  expect(readPages('2-4, 7', 8)).toEqual([2, 3, 4, 7])
  expect(readPages(' 7 ,2 – 4;3', 8)).toEqual([2, 3, 4, 7])
  expect(readPages('4-2', 8)).toEqual([2, 3, 4])
  expect(readPages('6-', 8)).toEqual([6, 7, 8])
  expect(readPages('0-2, 7-900, 12', 8)).toEqual([1, 2, 7, 8])
  expect(readPages('٢-٤، ٧', 8)).toEqual([2, 3, 4, 7])
  expect(readPages('۲ تا ۴', 8)).toEqual([2, 4])
  expect(readPages('２～４、７', 8)).toEqual([2, 3, 4, 7])
  expect(readPages('all, none -3', 8)).toEqual([3])
  expect(readPages('99999999999999999999-', 8)).toEqual([])
})

test('writes them as short as possible', () => {
  expect(writePages([2, 3, 4, 7])).toBe('2-4, 7')
  expect(writePages([1, 2])).toBe('1-2')
  expect(writePages([])).toBe('')
})

test('gives files a name that can be read', () => {
  expect(pagesName([7])).toBe('page 7')
  expect(pagesName([2, 3, 4, 7])).toBe('pages 2-4, 7')
  expect(pagesName([1, 3, 5, 7, 9])).toBe('5 pages')
})

test('pages get as many pixels as they need, but huge ones do not get out of hand', () => {
  const pixels = (width: number, height: number, dpi: number) =>
    [width, height].map((side) => Math.round(side * scaleOf(width, height, dpi)))
  expect(pixels(595, 842, 200)).toEqual([1653, 2339])
  expect(pixels(842, 595, 100)).toEqual([1169, 826])
  // A scan whose pixels were taken for points.
  expect(pixels(2480, 3508, 200)).toEqual([3535, 5000])
})
