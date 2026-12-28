import { expect, test } from 'vitest'
import { describe, directionOf, isUsual, orders, type By } from './order'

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
  expect(orders(false).map(([by]) => by)).toEqual(['name', 'modified', 'created', 'size'])
  const usual = orders(true).flatMap(([by]) =>
    [false, true].filter((r) => isUsual({ by, reversed: r })).map(() => by)
  )
  expect(usual).toEqual(['name'])
})
