/** Where a menu opens. */
export interface Place {
  x: number
  y: number
  /** The menu ends at `x` instead of starting there. */
  end?: boolean
  /** The button that opened it, which closes it again. */
  button?: HTMLElement
}

/** Under a button, in line with its left side or, for a button at the end of a bar, with its right side. */
export function below(button: HTMLElement, side: 'start' | 'end' = 'start'): Place {
  const { left, right, bottom } = button.getBoundingClientRect()
  const end = side === 'end'
  return { x: end ? right : left, y: bottom + 4, end, button }
}
