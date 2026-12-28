/** The orders that files can be in, and what they are called. */
import { inWords } from './format'

export const BY = ['name', 'modified', 'created', 'size'] as const
export type By = (typeof BY)[number]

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

const NAMES: Record<By, string> = {
  name: 'Name',
  modified: 'Date modified',
  created: 'Date created',
  size: 'Size'
}

/** With subfolders, names are only in order within each folder. */
export const nameOf = (by: By, subfolders: boolean) =>
  by === 'name' && subfolders ? 'Folder and name' : NAMES[by]

export const isUsual = ({ by, reversed }: Order) => by === 'name' && !reversed

/** The letters of the alphabet stay as they are. */
export function directionOf({ by, reversed }: Order): string {
  const direction = DIRECTIONS[by][reversed ? 1 : 0]
  return by === 'name' ? direction : inWords(direction)
}

export const describe = (order: Order, subfolders: boolean) =>
  `${inWords(nameOf(order.by, subfolders))}, ${directionOf(order)}`
