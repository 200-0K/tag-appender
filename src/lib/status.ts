/** What the line at the top says. It is quiet when nothing happens, and there is only ever one thing in it. */
import type { Job, Library } from './api'
import { number, plural } from './format'
import { directionOf, isUsual } from './order'

export interface Message {
  text: string
  kind: 'done' | 'undone' | 'note' | 'problem'
  at: number
  /** Until someone has looked at it, as problems do. */
  stays: boolean
  /** Goes to what it is about. */
  show?: () => void
  errors?: string[]
}

export interface Status {
  text: string
  icon: 'check' | 'back' | 'warning' | 'busy' | 'download' | null
  /** Numbers that change while the text stays. */
  count?: string
  /** In percent. */
  progress?: number
  action?: 'cancel' | 'show' | 'details' | 'update'
}

export interface Now {
  job: Job | null
  /** It was cancelled, and is about to end. */
  stopping: boolean
  message: Message | null
  library: Library
  /** Whether it takes long enough to say so. */
  reading: boolean
  /** The progress of its download is a share of 1. */
  update: { version: string; progress: number | null } | null
}

const ICONS = { done: 'check', undone: 'back', note: null, problem: 'warning' } as const

/** What there is behind a message. */
export const more = ({ errors, show }: Message) => (errors?.length ? 'details' : show ? 'show' : undefined)

export function statusOf({ job, stopping, message, library, reading, update }: Now): Status {
  if (job && stopping) return { text: 'Stopping', icon: 'busy' }
  if (job) {
    const { label: text, done, total, percent } = job
    return {
      text,
      icon: 'busy',
      count: percent ? `${done}%` : total > 1 ? `${number(done)} of ${number(total)}` : undefined,
      progress: (done / Math.max(1, total)) * 100,
      action: 'cancel'
    }
  }
  if (message) {
    const { text, kind, stays } = message
    return { text, icon: ICONS[kind], action: more(message) ?? (stays ? 'details' : undefined) }
  }
  if (reading) return { text: 'Reading the folder', icon: 'busy', count: plural(library.total, 'file') }
  if (update && update.progress !== null) {
    const progress = Math.round(update.progress * 100)
    return { text: `Downloading version ${update.version}`, icon: 'busy', count: `${progress}%`, progress }
  }
  if (update) return { text: `Version ${update.version} is ready`, icon: 'download', action: 'update' }
  const { shown, total, order, scanning } = library
  if (total === 0) return { text: scanning ? '' : 'No files', icon: null }
  const files = shown < total ? `${number(shown)} of ${plural(total, 'file')}` : plural(total, 'file')
  return { text: isUsual(order) ? files : `${files}, ${directionOf(order)}`, icon: null }
}

/** A piece of a sentence. Names can be shortened, but not their `end`. */
export type Piece = { text: string } | { start: string; end: string }

const [OPEN, CLOSE] = ['\u2068', '\u2069']

const plain = (text: string) => text.replaceAll(OPEN, '').replaceAll(CLOSE, '')

export const named = (name: string) => OPEN + plain(name) + CLOSE

export function pieces(text: string): Piece[] {
  return text
    .split(/(\u2068[^\u2069]*\u2069)/)
    .filter(Boolean)
    .map((part) => (part.startsWith(OPEN) ? shortenable(plain(part)) : { text: plain(part) }))
}

/** The end of a name tells files apart: the last word, such as "v3" or "(2)", and the kind of file. */
function shortenable(name: string): Piece {
  const dot = name.lastIndexOf('.')
  const base = dot > 0 && name.length - dot <= 12 ? dot : name.length
  const word = name.lastIndexOf(' ', base - 1)
  const at = word > 0 && base - word <= 9 ? word : base
  return { start: name.slice(0, at), end: name.slice(at) }
}

export function ago(at: number, now: number): string {
  const minutes = Math.floor((now - at) / 60_000)
  if (minutes < 1) return 'just now'
  if (minutes < 60) return `${minutes} min ago`
  return new Date(at).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' })
}
