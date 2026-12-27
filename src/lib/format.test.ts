import { describe, expect, it } from 'vitest'
import { folderParts } from './format'

describe('the parts of a folder', () => {
  const parts = (path: string) => folderParts(path).map((part) => part.join(''))

  it('keep its own name apart from those above it', () => {
    expect(parts('D:\\Pictures\\Family photos')).toEqual(['D:\\Pictures', '\\Family photos'])
    expect(parts('Japan/Kyoto/Day 1')).toEqual(['Japan/Kyoto', '/Day 1'])
    expect(parts('\\\\server\\photos')).toEqual(['\\\\server', '\\photos'])
    expect(parts('/home/me/pictures/')).toEqual(['/home/me', '/pictures/'])
  })

  it('are only one where there is nothing above it', () => {
    for (const path of ['Japan', 'D:\\', 'D:', '/', '/home', '']) expect(parts(path)).toEqual(['', path])
  })

  it('have every name by itself', () => {
    expect(folderParts('صور/旅行/Day 1')).toEqual([
      ['صور', '/', '旅行'],
      ['', '/', 'Day 1']
    ])
  })
})
