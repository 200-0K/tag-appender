import { describe, expect, it } from 'vitest'
import type { Library } from './api'
import { ago, named, pieces, statusOf, type Message, type Now } from './status'

const library: Library = {
  total: 1204,
  shown: 1204,
  tagged: 312,
  bookmarked: 0,
  order: { by: 'name', reversed: false },
  scanning: false,
  unreadable: []
}
const quiet: Now = { job: null, stopping: false, message: null, library, reading: false, update: null }
const message: Message = { text: 'Tagged a', kind: 'done', at: 0, stays: false }
const job = { label: 'Auto tagging', done: 1240, total: 8000, percent: false }

describe('what the line says', () => {
  it('counts files when nothing happens', () => {
    expect(statusOf(quiet).text).toBe('1,204 files')
    expect(statusOf({ ...quiet, library: { ...library, shown: 386 } }).text).toBe('386 of 1,204 files')
    expect(statusOf({ ...quiet, library: { ...library, shown: 0, total: 1 } }).text).toBe('0 of 1 file')
    expect(statusOf({ ...quiet, library: { ...library, shown: 0, total: 0 } }).text).toBe('No files')
  })

  it('says the order if it is not the usual one', () => {
    const says = (order: Library['order'], shown = 1204) =>
      statusOf({ ...quiet, library: { ...library, order, shown } }).text
    expect(says({ by: 'modified', reversed: false })).toBe('1,204 files, newest first')
    expect(says({ by: 'name', reversed: true })).toBe('1,204 files, Z to A')
    expect(says({ by: 'size', reversed: true }, 386)).toBe('386 of 1,204 files, smallest first')
    expect(says({ by: 'name', reversed: false })).toBe('1,204 files')
  })

  it('does not call a folder empty that is still being read', () => {
    const scanning = { ...library, shown: 0, total: 0, scanning: true }
    expect(statusOf({ ...quiet, library: scanning }).text).toBe('')
    expect(statusOf({ ...quiet, library: scanning, reading: true })).toMatchObject({
      text: 'Reading the folder',
      count: '0 files'
    })
  })

  it('puts running work first, then what happened, then a new version', () => {
    const update = { version: '3.2.0', progress: null }
    const all: Now = { ...quiet, job, message, reading: true, update }
    expect(statusOf(all)).toMatchObject({
      text: 'Auto tagging',
      count: '1,240 of 8,000',
      progress: 15.5,
      action: 'cancel'
    })
    expect(statusOf({ ...all, stopping: true })).toEqual({ text: 'Stopping', icon: 'busy' })
    expect(statusOf({ ...all, job: null }).text).toBe('Tagged a')
    expect(statusOf({ ...all, job: null, message: null }).text).toBe('Reading the folder')
    expect(statusOf({ ...quiet, update })).toMatchObject({ text: 'Version 3.2.0 is ready', action: 'update' })
    expect(statusOf({ ...quiet, update: { ...update, progress: 0.434 } })).toMatchObject({
      count: '43%',
      progress: 43
    })
  })

  it('offers what goes with it', () => {
    const show = () => {}
    expect(statusOf({ ...quiet, message: { ...message, show } }).action).toBe('show')
    expect(statusOf({ ...quiet, message: { ...message, show, errors: ['a'] } }).action).toBe('details')
    expect(statusOf({ ...quiet, message: { ...message, stays: true } }).action).toBe('details')
    expect(statusOf({ ...quiet, message: { ...message, errors: [] } }).action).toBe(undefined)
    expect(statusOf({ ...quiet, job: { ...job, done: 43, total: 100, percent: true } }).count).toBe('43%')
    // Nothing is known yet, or there is only one step.
    for (const total of [0, 1])
      expect(statusOf({ ...quiet, job: { ...job, done: 0, total } })).toMatchObject({
        count: undefined,
        progress: 0
      })
  })
})

describe('names in a sentence', () => {
  const ends = (name: string) => pieces(named(name))[0]!

  it('keep their last word and the kind of file', () => {
    expect(ends('Trip to the lake (final edit) v3.mp4')).toEqual({
      start: 'Trip to the lake (final edit)',
      end: ' v3.mp4'
    })
    expect(ends('夏の思い出 最終版.mp4')).toEqual({ start: '夏の思い出', end: ' 最終版.mp4' })
    expect(ends('رحلة إلى البحر.mp4')).toEqual({ start: 'رحلة إلى', end: ' البحر.mp4' })
    expect(ends('photo.jpg')).toEqual({ start: 'photo', end: '.jpg' })
    expect(ends('Donaudampfschifffahrtsgesellschaft.png')).toMatchObject({ end: '.png' })
  })

  it('can be anything', () => {
    expect(ends('done')).toEqual({ start: 'done', end: '' })
    expect(ends('.gitignore')).toEqual({ start: '.gitignore', end: '' })
    expect(ends('My tags')).toEqual({ start: 'My', end: ' tags' })
    expect(ends(' x')).toEqual({ start: ' x', end: '' })
    expect(ends('Dr. Who and the very long story')).toEqual({
      start: 'Dr. Who and the very long',
      end: ' story'
    })
    expect(ends('')).toEqual({ start: '', end: '' })
  })

  it('stand between the other words', () => {
    const text = `Tagged ${named('a b.png')} → ${named('done')}`
    expect(pieces(text)).toEqual([
      { text: 'Tagged ' },
      { start: 'a', end: ' b.png' },
      { text: ' → ' },
      { start: 'done', end: '' }
    ])
    expect(pieces('Tagged 240 files')).toEqual([{ text: 'Tagged 240 files' }])
    expect(pieces(named('a\u2069b\u2068'))).toEqual([{ start: 'ab', end: '' }])
  })
})

it('says how long ago something was', () => {
  const now = new Date(2026, 0, 2, 15, 30).getTime()
  expect(ago(now - 59_000, now)).toBe('just now')
  expect(ago(now + 5000, now)).toBe('just now')
  expect(ago(now - 60_000, now)).toBe('1 min ago')
  expect(ago(now - 59 * 60_000, now)).toBe('59 min ago')
  expect(ago(now - 85 * 60_000, now)).toBe('14:05')
})
