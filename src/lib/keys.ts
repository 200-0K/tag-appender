/**
 * The key as shortcuts name it. On a keyboard with Arabic, Greek, Japanese or Russian letters, the place of the key
 * counts, so that shortcuts work there too. What an input method takes, such as Enter to confirm a Japanese word, is
 * no key at all.
 */
export function keyName(e: KeyboardEvent): string {
  if (e.isComposing) return ''
  if (e.key.length > 1 && e.key !== 'Process') return e.key
  const letter = /^Key([A-Z])$/.exec(e.code)?.[1]
  return (e.key.length === 1 && e.key <= '~' ? e.key : (letter ?? e.key)).toLowerCase()
}
