import { describe, expect, it } from 'vitest'
import type { TagList } from './api'
import { compare, linesOf, read, write } from './listText'

/** A list from groups with their tags, where the first one has none. */
function list(...sections: [string | null, string[]][]): TagList {
  const groups = sections.flatMap(([name], id) => (name === null ? [] : { id, name }))
  const tags = sections.flatMap(([name, tags], group) =>
    tags.map((tag) => ({ id: 0, name: tag, group: name === null ? null : group, locked: false }))
  )
  return { id: 1, name: 'Main', groups, tags: tags.map((tag, id) => ({ ...tag, id })) }
}
const some = list([null, ['food', 'see']], ['Light', ['dawn', 'dusk']], ['مكان', ['بحر', 'Straße']])
const TEXT = 'food\nsee\n\n# Light\ndawn\ndusk\n\n# مكان\nبحر\nStraße\n'

describe('a list as text', () => {
  it('is one tag per line, with a heading for each group', () => {
    expect(write(some)).toBe(TEXT)
    expect(write(list())).toBe('')
    expect(write(list(['Empty', []], ['Light', ['dawn']]))).toBe('# Empty\n\n# Light\ndawn\n')
  })

  it('comes back as it was, whatever the names look like', () => {
    const odd = list(
      [null, ['# not a group', '\\# x', '\\\\## y', '#hashtag', '#', '\\', '- a', '＃　空']],
      ['# 1', ['a b']]
    )
    const { added, deleted, moved, newGroups, deletedGroups, sorted } = compare(odd, read(write(odd)))
    expect([added, deleted, moved, newGroups, deletedGroups, sorted]).toEqual([[], [], [], [], [], false])
  })

  it('keeps a tag that has commas of its own', () => {
    const odd = list([null, ['朝、夜', 'a，b', '# 朝、夜']], ['Light', ['صبح، مساء']])
    const { added, deleted } = compare(odd, read(write(odd), linesOf(odd)))
    expect([added, deleted]).toEqual([[], []])
    expect(read('朝、夜\n朝、昼', linesOf(odd))[0]!.tags).toEqual(['朝、夜', '朝', '昼'])
  })

  it('reads what people and other apps write', () => {
    expect(read('a, b，c\r\n  d  \n\n## Light \n朝、夜\n＃　場所\n海\n#sea\n# \n')).toEqual([
      { group: null, tags: ['a', 'b', 'c', 'd'] },
      { group: 'Light', tags: ['朝', '夜'] },
      { group: '場所', tags: ['海', '#sea', '#'] }
    ])
    expect(read('Cafe\u0301')[0]!.tags).toEqual(['Café'])
  })
})

describe('what saving a text changes', () => {
  const changes = (text: string) => {
    const all = compare(some, read(text))
    return Object.fromEntries(
      Object.entries(all).filter(([, value]) => value === true || (value && value.length))
    )
  }

  it('is nothing for the same text', () => {
    expect(changes(TEXT)).toEqual({})
    // Tags without a group can be anywhere before the first heading only, but blank lines are free.
    expect(changes(TEXT.replaceAll('\n\n', '\n'))).toEqual({})
  })

  it('is what is new, gone and in another group', () => {
    expect(changes('food\nsea\ndawn\n# Light\ndusk\n# Water\nبحر, lake')).toEqual({
      added: ['sea', 'lake'],
      deleted: ['see', 'Straße'],
      moved: ['dawn', 'بحر'],
      into: ['Ungrouped', 'Water'],
      newGroups: ['Water'],
      deletedGroups: ['مكان']
    })
  })

  it('is another order, of tags in a group or of groups', () => {
    expect(changes(TEXT.replace('dawn\ndusk', 'dusk\ndawn'))).toEqual({ sorted: true })
    expect(changes('food\nsee\n# مكان\nبحر\nStraße\n# Light\ndawn\ndusk')).toEqual({ sorted: true })
    // A new tag in between sorts nothing.
    expect(changes(TEXT.replace('dusk', 'noon\ndusk'))).toEqual({ added: ['noon'] })
  })

  it('counts a repeated tag where it is first', () => {
    expect(changes(`${TEXT}dawn\ndawn\nfood`)).toEqual({ repeated: ['dawn', 'food'] })
  })
})
