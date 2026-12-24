import { expect, test } from 'vitest'
import { keyName } from './keys'

const press = (key: string, code = '', isComposing = false, keyCode = 0) =>
  keyName({ key, code, isComposing, keyCode } as KeyboardEvent)

test('a shortcut is the letter, or its place on a keyboard with other letters', () => {
  expect(['g', 'G'].map((k) => press(k, 'KeyG'))).toEqual(['g', 'g'])
  expect(['п', 'ل', 'γ', 'ㅎ', 'き', 'Process'].map((k) => press(k, 'KeyG'))).toEqual(Array(6).fill('g'))
  // The letters of a French keyboard are in other places. What is printed on the key counts.
  expect(press('a', 'KeyQ')).toBe('a')
  expect(['Enter', 'ArrowLeft', ' ', '?'].map((k) => press(k, 'Slash'))).toEqual([
    'Enter',
    'ArrowLeft',
    ' ',
    '?'
  ])
})

test('keys that write a Japanese, Chinese or Korean word are left to it', () => {
  expect(['Enter', 'Escape', 'g'].map((k) => press(k, 'KeyG', true))).toEqual(['', '', ''])
  // On macOS, the word has ended before the key that ended it is told of.
  expect(['Enter', 'Escape', 'ArrowDown'].map((k) => press(k, k, false, 229))).toEqual(['', '', ''])
  // With an input method on that writes nothing at the moment, letters are shortcuts.
  expect(press('Process', 'KeyG', false, 229)).toBe('g')
})
