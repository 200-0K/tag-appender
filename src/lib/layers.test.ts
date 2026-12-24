import { describe, expect, test } from 'vitest'
import type { LayerRow } from './api'
import {
  change,
  count,
  depth,
  fromPercent,
  listed,
  note,
  only,
  percent,
  pick,
  same,
  seen,
  type Look
} from './layers'

const row = (name: string, more: Partial<LayerRow> = {}): LayerRow => ({
  name,
  what: 'picture',
  visible: true,
  opacity: 255,
  clipped: false,
  inexact: null,
  group: null,
  ...more
})

/** From the bottom to the top, like in the file: a group comes after what is in it. */
const rows = [
  row('sky'),
  row('hills', { group: 4 }),
  row('light', { group: 4, clipped: true }),
  row('stars', { group: 4, visible: false }),
  row('land', { what: 'group', group: 6 }),
  row('title', { group: 6, inexact: 'Shadow' }),
  row('all', { what: 'group' }),
  row('curves', { what: 'adjustment', inexact: 'Adjustment', visible: false })
]
const at = (...names: string[]) => new Set(names.map((n) => rows.findIndex((r) => r.name === n)))
const names = (looks: readonly Look[]) => rows.filter((_, at) => looks[at]!.visible).map((r) => r.name)
const visible = (looks: readonly Look[]) => rows.filter((_, i) => seen(rows, looks)[i]).map((r) => r.name)

describe('what can be seen', () => {
  test('as it was saved', () => {
    expect(visible(rows)).toEqual(['sky', 'hills', 'light', 'land', 'title', 'all'])
    expect(count(rows, rows)).toEqual({ seen: 4, all: 6 })
  })
  test('a hidden group hides everything in it', () => {
    expect(visible(change(rows, at('all'), { visible: false }))).toEqual(['sky'])
    expect(visible(change(rows, at('land'), { opacity: 0 }))).toEqual(['sky', 'title', 'all'])
  })
  test('a layer goes with the one it is clipped to', () => {
    expect(visible(change(rows, at('hills'), { visible: false }))).toEqual(['sky', 'land', 'title', 'all'])
  })
})

describe('only some layers', () => {
  test('with the groups they are in', () => {
    expect(names(only(rows, rows, at('title')))).toEqual(['title', 'all'])
    expect(names(only(rows, rows, at('stars', 'sky')))).toEqual(['sky', 'stars', 'land', 'all'])
  })
  test('with what they are clipped to', () => {
    expect(names(only(rows, rows, at('light')))).toEqual(['hills', 'light', 'land', 'all'])
  })
  test('a group stays as it is inside', () => {
    expect(names(only(rows, rows, at('land')))).toEqual(['hills', 'light', 'land', 'all'])
    expect(names(only(rows, rows, at('all')))).toEqual(['hills', 'light', 'land', 'title', 'all'])
  })
})

describe('the list', () => {
  const all = listed(rows, new Set())
  test('goes from the top to the bottom, with a group before what is in it', () => {
    expect(all.map((i) => rows[i]!.name).join()).toBe('curves,all,title,land,stars,light,hills,sky')
    expect(all.map((i) => depth(rows, i))).toEqual([0, 0, 1, 1, 2, 2, 2, 0])
  })
  test('without what is in closed groups', () => {
    expect(listed(rows, at('all'))).toEqual([7, 6, 0])
    expect(listed(rows, at('land'))).toEqual([7, 6, 5, 4, 0])
  })
  test('selecting', () => {
    const one = pick(new Set(), 5, all, false, false)
    expect([...one]).toEqual([5])
    expect([...pick(one, 5, all, false, false)]).toEqual([])
    expect([...pick(one, 3, all, false, false)]).toEqual([3])
    expect([...pick(one, 3, all, true, false)]).toEqual([5, 3])
    expect([...pick(new Set([5, 3]), 5, all, true, false)]).toEqual([3])
    const range = pick(one, 2, all, false, true)
    expect([...range]).toEqual([5, 4, 3, 2])
    expect([...pick(range, 7, all, false, true)], 'from the first one').toEqual([5, 7, 6])
    expect([...pick(one, 0, [0], false, true)], 'the first one is in a closed group').toEqual([0])
  })
})

test('opacity in percent stays the same when it is set again', () => {
  for (let p = 0; p <= 100; p++) expect(percent(fromPercent(p))).toBe(p)
  const half = change(rows, at('sky'), { opacity: fromPercent(50) })
  expect(same(half, rows)).toBe(false)
  expect(same(change(half, at('sky'), { opacity: 255 }), rows)).toBe(true)
})

test('says what is missing, but only for what can be seen', () => {
  expect(note(rows, rows)).toBe('The shadow of “title” is not drawn.')
  expect(note(rows, change(rows, at('all'), { visible: false }))).toBeNull()
  const both = change(rows, at('curves'), { visible: true })
  expect(note(rows, both)).toBe('2 layers look different in Photoshop.')
  expect(note(rows, only(rows, both, at('curves')))).toBe('The adjustment “curves” is not drawn.')
})
