/** The orders that files can be in, and what they are called. */
export type By = 'name' | 'modified' | 'created' | 'size'

export interface Order {
  by: By
  /** Not the way that one looks for first, such as the newest files. */
  reversed: boolean
}

const DATES = ['Newest first', 'Oldest first'] as const

/** The usual direction comes first. */
export const DIRECTIONS: Record<By, readonly [string, string]> = {
  name: ['A to Z', 'Z to A'],
  modified: DATES,
  created: DATES,
  size: ['Largest first', 'Smallest first']
}

const NAMES = { name: 'Name', modified: 'Date modified', created: 'Date created', size: 'Size' }

/** With subfolders, names are only in order within each folder. */
export const orders = (subfolders: boolean): [By, string][] =>
  Object.entries(subfolders ? { ...NAMES, name: 'Folder and name' } : NAMES) as [By, string][]

export const isUsual = ({ by, reversed }: Order) => by === 'name' && !reversed

/** For the middle of a sentence. The letters of the alphabet stay as they are. */
const inWords = (text: string) => text[0]!.toLowerCase() + text.slice(1)

export function directionOf({ by, reversed }: Order): string {
  const direction = DIRECTIONS[by][reversed ? 1 : 0]
  return by === 'name' ? direction : inWords(direction)
}

export const describe = (order: Order, subfolders: boolean) =>
  `${inWords(orders(subfolders).find(([by]) => by === order.by)![1])}, ${directionOf(order)}`
