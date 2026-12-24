import { expect, test } from 'vitest'
import { bars, exact, readTime, timeName } from './time'

test('times are written as exactly as needed', () => {
  expect([0, 4.2, 4.256, 59.999, 61, 3723.05].map((t) => exact(t))).toEqual([
    '0:00.0',
    '0:04.2',
    '0:04.26',
    '1:00.0',
    '1:01.0',
    '1:02:03.05'
  ])
  expect(exact(7.55, 1)).toBe('0:07.6')
})

test('times can be typed in many ways', () => {
  expect(['4.2', '0:04.2', '1:02:03.5', '2:3', '7,5', ' ٠:٠٧٫٥ ', '１：３０', '90'].map(readTime)).toEqual([
    4.2, 4.2, 3723.5, 123, 7.5, 7.5, 90, 90
  ])
  expect(['', 'soon', '1:', ':5', '-3', '1:2:3:4', '1.2.3'].map(readTime)).toEqual(Array(7).fill(null))
})

test('what is written can be read again', () => {
  for (const time of [0, 0.05, 59.99, 60, 3599.9, 7322.13]) expect(readTime(exact(time))).toBeCloseTo(time, 5)
})

test('the time in a name has nothing that is not allowed there, and never lies ahead', () => {
  expect([7.5, 7.59, 0, 75.01, 3723.4].map(timeName)).toEqual([
    '0m07.5s',
    '0m07.5s',
    '0m00.0s',
    '1m15.0s',
    '1h02m03.4s'
  ])
})

test('bars show the loudest of what they stand for', () => {
  expect(bars([10, 20, 5, 40], 4, 2)).toEqual([0.5, 1])
  expect(bars([10, 20], 4, 4)).toEqual([0.5, 1, 0, 0])
  expect(bars([50, 100], 2, 4)).toEqual([0.5, 0.5, 1, 1])
  expect(bars([], 256, 3)).toEqual([0, 0, 0])
})
