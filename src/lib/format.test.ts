import { describe, expect, it } from 'vitest'
import { folderParts, whereabouts } from './format'

describe('the folder of a file', () => {
  const of = (path: string, folder: string) => {
    const name = path.split(path.includes('\\') ? '\\' : '/').at(-1)!
    return whereabouts({ path, name, folder })
  }

  it('begins with the opened folder', () => {
    expect(of('D:\\Pictures\\Family\\a.jpg', '')).toBe('Family')
    expect(of('D:\\Pictures\\Family\\Japan\\Day 1\\a.jpg', 'Japan\\Day 1')).toBe('Family\\Japan\\Day 1')
    expect(of('/home/me/旅行/京都/a.jpg', '京都')).toBe('旅行/京都')
    expect(of('\\\\server\\photos\\2024\\a.jpg', '2024')).toBe('photos\\2024')
  })

  it('is the drive when that is the opened folder', () => {
    expect(of('D:\\a.jpg', '')).toBe('D:')
    expect(of('D:\\Japan\\a.jpg', 'Japan')).toBe('D:\\Japan')
    expect(of('/a.jpg', '')).toBe('/')
    expect(of('/japan/a.jpg', 'japan')).toBe('/japan')
  })

  it('is the whole path after the file was moved somewhere else', () => {
    expect(of('E:\\done\\a.jpg', 'E:\\done')).toBe('E:\\done')
    expect(of('/mnt/done/a.jpg', '/mnt/done')).toBe('/mnt/done')
    expect(of('/a.jpg', '/')).toBe('/')
  })

  it('can have a name with a backslash where that is allowed', () => {
    expect(whereabouts({ path: '/home/a\\b/c.jpg', name: 'c.jpg', folder: '' })).toBe('a\\b')
  })
})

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
