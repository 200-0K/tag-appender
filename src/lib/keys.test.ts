import { expect, test } from 'vitest'
import { keyName } from './keys'

const press = (key: string, code = '', isComposing = false) =>
  keyName({ key, code, isComposing } as KeyboardEvent)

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
})
