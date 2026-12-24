/** Makes for the app what only the web view can make: pages of a PDF, and SVGs that need a web page. */

import { Channel } from '@tauri-apps/api/core'
import { deliver, type Ask, type Made } from './api'
import { Printer } from './pdf'
import { drawSvg } from './svg'

function make(ask: Ask, printer: Printer): Promise<Made> {
  switch (ask.kind) {
    case 'svg':
      return drawSvg(ask.address, ask.cut)
    case 'page':
      return printer.draw(ask.path, ask)
    case 'pages':
      return printer.extract(ask.path, ask.pages)
    case 'count':
      return printer.count(ask.path)
  }
}

/** Answers the app for as long as `task` takes. */
export async function drawing<T>(task: (ask: Channel<Ask>) => Promise<T>): Promise<T> {
  const printer = new Printer()
  const ask = new Channel<Ask>(async (ask) => {
    const made = await make(ask, printer).catch((e) => ({
      error: e instanceof Error ? e.message : String(e)
    }))
    await deliver(ask.id, made)
  })
  try {
    return await task(ask)
  } finally {
    printer.close()
  }
}
