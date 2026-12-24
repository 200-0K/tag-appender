import { describe, expect, test } from 'vitest'
import type { LayerRow, Nature, Row } from './api'
import { note, type Look } from './layers'
import { all, isPicture, QUALITY, quickLayers, quickPage, quickView } from './saving'

const file = (name: string, nature: Nature = 'plain') => ({ name, viewer: 'picture', nature }) as Row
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
const wanted = (added: string, format: string, looks: number[] | null) => ({
  name: { added },
  kind: 'picture',
  format,
  quality: QUALITY,
  ...all(looks)
})
/** From the bottom to the top. */
const rows = [
  row('空'),
  row('Луна', { opacity: 128 }),
  row('عنوان', { inexact: 'Shadow', visible: false }),
  row('Curves', { what: 'adjustment', inexact: 'Adjustment' })
]

const untouched = { known: false, changed: false, drawn: false, rows: [], looks: [], note: null }
const changed = (looks: Look[]) => {
  return { known: true, changed: true, drawn: true, rows, looks, note: note(rows, looks) }
}

describe('a picture', () => {
  test('becomes a PNG, and a PNG becomes a JPG', () => {
    expect(quickView(file('a.jpg'), untouched)).toEqual({
      text: 'Save as PNG',
      files: [wanted('', 'png', null)],
      note: null
    })
    expect(quickView(file('a.PNG'), untouched).text).toBe('Save as JPG')
    expect(quickView(file('png.psd'), untouched).text).toBe('Save as PNG')
  })

  test('that moves says which one it is', () => {
    const { text, files } = quickView(file('a.gif', 'animation'), untouched)
    expect([text, files[0]!.name]).toEqual(['Save first picture as PNG', { added: 'first picture' }])
  })

  test('is saved with the layers that are seen', () => {
    const looks = rows.map((r) => ({ ...r, visible: r.name !== '空' }))
    expect(quickView(file('a.psd', 'layers'), changed(looks))).toEqual({
      text: 'Save this view as PNG',
      files: [wanted('3 layers', 'png', [0, 128, 255, 255])],
      note: '2 layers look different in Photoshop.'
    })
    const none = rows.map((r) => ({ ...r, visible: false }))
    expect(quickView(file('a.psd', 'layers'), changed(none)).files).toEqual([])
  })

  test('is not every file', () => {
    expect(isPicture(file('a.jpg'))).toBe(true)
    expect(isPicture({ ...file('a.mp4'), viewer: 'player' })).toBe(false)
  })
})

describe('layers', () => {
  const quick = (...picks: number[]) => quickLayers(rows, rows, new Set(picks))

  test('one is saved by itself, also if it is hidden', () => {
    expect(quick(2)).toEqual([
      {
        text: 'Save “عنوان” as PNG',
        files: [wanted('عنوان', 'png', [0, 0, 255, 0])],
        note: 'The shadow of “عنوان” is not drawn.'
      }
    ])
  })

  test('several are saved in one or as separate ones, from the top to the bottom', () => {
    const [one, each] = quick(0, 1)
    expect(one).toEqual({
      text: 'Save 2 layers in one PNG',
      files: [wanted('2 layers', 'png', [255, 128, 0, 0])],
      note: null
    })
    expect(each!.text).toBe('Save as 2 separate PNGs')
    expect(each!.files).toEqual([wanted('Луна', 'png', [0, 128, 0, 0]), wanted('空', 'png', [255, 0, 0, 0])])
  })

  test('without pixels of their own cannot be saved', () => {
    expect(quick(3)).toEqual([{ text: 'Save “Curves” as PNG', files: [], note: null }])
    expect(quick(0, 3).map((q) => q.files.length)).toEqual([1, 1])
  })
})

test('a page is saved as a picture or as a document of its own', () => {
  const [picture, document] = quickPage(3)
  expect(picture!.files).toEqual([{ ...wanted('page 3', 'png', null), page: { number: 3, dpi: 200 } }])
  expect(document!.files).toEqual([{ name: { added: 'page 3' }, kind: 'pages', pages: [3] }])
})
