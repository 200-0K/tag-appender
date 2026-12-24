import { describe, expect, test } from 'vitest'
import {
  fold,
  carry,
  click,
  difference,
  drop,
  isReset,
  mark,
  NOTHING,
  reset,
  split,
  type Choice,
  type Known,
  type ListTag
} from './tags'

const list = (...names: string[]): ListTag[] =>
  names.map((n) => ({ name: n.replace('!', ''), locked: n.endsWith('!') }))
const file = (...tags: string[]): Known => ({ total: 1, counts: new Map(tags.map((t) => [t, 1])) })
const files = (total: number, counts: Record<string, number>): Known => ({
  total,
  counts: new Map(Object.entries(counts))
})
const on = (c: Choice) => [...c.on].sort().join(',')

describe('one file, as in version 2', () => {
  const tags = list('dog', 'park', 'sunny', 'blurry')
  const start = reset(file('dog', 'park', 'sunny', 'notinlist'), tags)

  test('starts with the tags of the file', () => expect(on(start)).toBe('dog,notinlist,park,sunny'))
  test('knows whether there is anything to reset', () => {
    const known = file('dog', 'park', 'sunny', 'notinlist')
    expect(isReset(start, known, tags)).toBe(true)
    const changed = click(start, 'blurry', false, tags)
    expect(isReset(changed, known, tags)).toBe(false)
    expect(isReset(click(changed, 'blurry', false, tags), known, tags)).toBe(true)
  })
  test('a click selects only that tag', () => expect(on(click(start, 'blurry', true, tags))).toBe('blurry'))
  test('a click on a selected tag clears everything', () =>
    expect(on(click(start, 'dog', true, tags))).toBe(''))
  test('Ctrl+click changes only that tag', () => {
    expect(on(click(start, 'blurry', false, tags))).toBe('blurry,dog,notinlist,park,sunny')
    expect(on(click(start, 'dog', false, tags))).toBe('notinlist,park,sunny')
  })
  test('the selection carries over to the next file, except tags outside the list', () => {
    expect(on(carry(start, file('cat'), tags, false))).toBe('cat,dog,park,sunny')
  })
  test('locked tags are always selected', () => {
    const tags = list('dog', 'raw!')
    expect(on(reset(file(), tags))).toBe('raw')
    expect(on(click(reset(file(), tags), 'dog', true, tags))).toBe('dog,raw')
    expect(on(click(reset(file(), tags), 'raw', false, tags))).toBe('')
  })
})

describe('many files', () => {
  const tags = list('coast', 'mountain', 'desert', 'dawn', 'portfolio!')
  const known = files(9, { mountain: 9, coast: 3, desert: 1, fog: 9 })
  const start = reset(known, tags)

  test('shows what all, some and none of the files have', () => {
    const marks = ['mountain', 'fog', 'coast', 'desert', 'dawn', 'portfolio'].map((t) =>
      mark(t, start, known)
    )
    expect(marks).toEqual(['all', 'all', 'some', 'some', 'off', 'new'])
    expect(difference(start, known)).toEqual({ adds: 1, removes: 0 })
  })
  test('a click keeps nothing but that tag, like for one file', () => {
    const c = click(start, 'dawn', true, tags)
    expect([on(c), c.keep.size]).toEqual(['dawn,portfolio', 0])
    expect(mark('coast', c, known)).toBe('gone')
    expect(difference(c, known)).toEqual({ adds: 2, removes: 4 })
  })
  test('Ctrl+click goes from some to all to none and leaves the rest alone', () => {
    const all = click(start, 'coast', false, tags)
    expect([mark('coast', all, known), mark('desert', all, known)]).toEqual(['new', 'some'])
    expect(mark('coast', click(all, 'coast', false, tags), known)).toBe('gone')
  })
  test('only clicked tags carry over to the next batch', () => {
    const c = click(start, 'dawn', false, tags)
    expect(on(carry(c, files(2, {}), tags, true))).toBe('dawn,portfolio')
  })
})

test('an empty selection has nothing to show', () => {
  expect(mark('x', NOTHING, files(0, {}))).toBe('off')
  expect(split(' a, b,,a\r\nc d ')).toEqual(['a', 'b', 'c d'])
})

test('tags deleted from the list are deselected, unless a file has them', () => {
  const known: Known = { total: 1, counts: new Map([['sea', 1]]) }
  const choice = { on: new Set(['sea', 'red']), keep: new Set<string>(), picked: new Set(['red']) }
  const after = drop(choice, ['sea', 'red'], known)
  expect([...after.on]).toEqual(['sea'])
  expect([...after.picked]).toEqual([])
})

test('commas of every script separate, and look-alikes are one tag', () => {
  expect(split('猫、犬，海､قطة، 산')).toEqual(['猫', '犬', '海', 'قطة', '산'])
  expect(split('か\u3099き,がき')).toEqual(['がき'])
})

test('a search finds tags however they are written', () => {
  const found = (tag: string, search: string) => fold(tag).includes(fold(search))
  expect(found('Café', 'cafe') && found('ﾃｽﾄ', 'テスト') && found('İstanbul', 'istanbul')).toBe(true)
  expect(found('ΣΊΣΥΦΟΣ', 'σίσυφος') && found('ｶﾞｷﾞ', 'ガギ') && found('ПРИВЕТ', 'привет')).toBe(true)
  expect(found('ハハ', 'パパ')).toBe(false)
})
