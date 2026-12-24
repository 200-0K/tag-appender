/**
 * A tag list as text that anyone can edit: one tag per line, and a line like `# Light` starts a group.
 *
 * Tags come out as they went in, even one that looks like the start of a group. It gets a backslash in front.
 */

import type { Section, TagList } from './api'
import { split } from './tags'

const GROUP = /^[#＃]+\s+(.+)$/
const LIKE_A_GROUP = /^\\*[#＃]+\s/

type Tags = Pick<TagList, 'groups' | 'tags'>

const lineOf = ({ name }: { name: string }) => (LIKE_A_GROUP.test(name) ? `\\${name}` : name)

export function write({ groups, tags }: Tags): string {
  const lines = (group: number | null) => tags.filter((t) => t.group === group).map(lineOf)
  return [lines(null), ...groups.map(({ id, name }) => [`# ${name}`, ...lines(id)])]
    .filter((block) => block.length > 0)
    .map((block) => `${block.join('\n')}\n`)
    .join('\n')
}

/** The lines that are one tag, even with a comma of another language in it. */
export const linesOf = ({ tags }: Tags) => new Set(tags.map((tag) => lineOf(tag).normalize('NFC')))

/** Commas separate tags, except in lines that are `known` to be one. */
export function read(text: string, known: ReadonlySet<string> = new Set()): Section[] {
  const tagsOf = (line: string) => (known.has(line) ? [line] : split(line))
  const sections: Section[] = [{ group: null, tags: [] }]
  for (const line of text.normalize('NFC').split(/[\r\n]+/)) {
    const group = GROUP.exec(line.trim())?.[1]
    if (group) sections.push({ group, tags: [] })
    else {
      const tags = tagsOf(line.trim()).map((tag) => (LIKE_A_GROUP.test(tag) ? tag.replace(/^\\/, '') : tag))
      sections.at(-1)!.tags.push(...tags)
    }
  }
  return sections
}

/** What saving a text would do to a list. */
export interface Changes {
  added: string[]
  deleted: string[]
  /** Tags that go to another group, and the names of those groups. */
  moved: string[]
  into: string[]
  newGroups: string[]
  deletedGroups: string[]
  /** Something stays where it is, but in another order. */
  sorted: boolean
  /** Tags that are there more than once. Only the first one counts. */
  repeated: string[]
}

export const UNGROUPED = 'Ungrouped'

export function compare({ groups, tags }: Tags, sections: readonly Section[]): Changes {
  const same = (name: string) => name.normalize('NFC')
  const nameOf = new Map(groups.map((g) => [g.id, same(g.name)]))
  /** Every tag with its group, in the order of the list. */
  const before = new Map(tags.map((t) => [same(t.name), t.group === null ? null : nameOf.get(t.group)!]))
  const after = new Map<string, string | null>()
  const repeated = new Set<string>()
  for (const { group, tags } of sections)
    for (const tag of tags) {
      if (after.has(tag)) repeated.add(tag)
      else after.set(tag, group)
    }

  const moved = [...after].filter(([tag, group]) => before.has(tag) && before.get(tag) !== group)
  const groupsBefore = [...nameOf.values()]
  const groupsAfter = [...new Set(sections.flatMap(({ group }) => group ?? []))]

  const groupAt = new Map<string | null, number>(groupsBefore.map((name, at) => [name, at]))
  /** The tags that stay in their group, group by group. */
  const order = (all: Map<string, string | null>, other: Map<string, string | null>) =>
    [...all]
      .filter(([tag, group]) => other.get(tag) === group)
      .sort(([, a], [, b]) => (groupAt.get(a) ?? -1) - (groupAt.get(b) ?? -1))
      .map(([tag]) => tag)
  const differ = (a: readonly string[], b: readonly string[]) => a.some((name, at) => name !== b[at])
  return {
    added: [...after.keys()].filter((tag) => !before.has(tag)),
    deleted: [...before.keys()].filter((tag) => !after.has(tag)),
    moved: moved.map(([tag]) => tag),
    into: [...new Set(moved.map(([, group]) => group ?? UNGROUPED))],
    newGroups: groupsAfter.filter((name) => !groupsBefore.includes(name)),
    deletedGroups: groupsBefore.filter((name) => !groupsAfter.includes(name)),
    sorted:
      differ(order(before, after), order(after, before)) ||
      differ(
        groupsBefore.filter((name) => groupsAfter.includes(name)),
        groupsAfter.filter((name) => groupsBefore.includes(name))
      ),
    repeated: [...repeated]
  }
}
