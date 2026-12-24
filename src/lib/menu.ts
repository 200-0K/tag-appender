/** Where a menu opens. */
export interface Place {
  x: number
  y: number
  /** The button that opened it, which closes it again. */
  button?: HTMLElement
}

/** Under a button, in line with its left side, or with its right side for a menu of the given width. */
export function below(button: HTMLElement, width?: number): Place {
  const { left, right, bottom } = button.getBoundingClientRect()
  return { x: width === undefined ? left : right - width, y: bottom + 4, button }
}
