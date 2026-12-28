import { expect, test } from 'vitest'
import { BY, describe, directionOf, isUsual, type By } from './order'

test('an order is described in plain words', () => {
  const says = (by: By, reversed: boolean, subfolders = false) => describe({ by, reversed }, subfolders)
  expect(says('name', false)).toBe('name, A to Z')
  expect(says('name', true, true)).toBe('folder and name, Z to A')
  expect(says('modified', false)).toBe('date modified, newest first')
  expect(says('created', true, true)).toBe('date created, oldest first')
  expect(says('size', false)).toBe('size, largest first')
  expect(directionOf({ by: 'size', reversed: true })).toBe('smallest first')
})

test('only names from A to Z are the usual order', () => {
  const all = BY.flatMap((by) => [false, true].map((reversed) => ({ by, reversed })))
  expect(all.filter(isUsual)).toEqual([{ by: 'name', reversed: false }])
})
