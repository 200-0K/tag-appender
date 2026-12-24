/** Small valid files, so that the tests need nothing from outside. */

import fs from 'node:fs'
import path from 'node:path'
import zlib from 'node:zlib'

/** Videos, which are too much work to make here. */
export const media = (name) => fs.readFileSync(path.join(import.meta.dirname, 'media', name))

const crcTable = Array.from({ length: 256 }, (_, n) => {
  for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1
  return n >>> 0
})
const crc = (data) =>
  (data.reduce((c, b) => crcTable[(c ^ b) & 255] ^ (c >>> 8), 0xffffffff) ^ 0xffffffff) >>> 0

const u32 = (n) => {
  const b = Buffer.alloc(4)
  b.writeUInt32BE(n)
  return b
}
const u16 = (n) => u32(n).subarray(2)

/** A plain picture of one colour. */
export function png(width = 64, height = 48, [r, g, b] = [80, 140, 220]) {
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data])
    return Buffer.concat([u32(data.length), body, u32(crc(body))])
  }
  const row = Buffer.concat([Buffer.from([0]), Buffer.concat(Array(width).fill(Buffer.from([r, g, b])))])
  return Buffer.concat([
    Buffer.from('\x89PNG\r\n\x1a\n', 'latin1'),
    chunk('IHDR', Buffer.concat([u32(width), u32(height), Buffer.from([8, 2, 0, 0, 0])])),
    chunk('IDAT', zlib.deflateSync(Buffer.concat(Array(height).fill(row)))),
    chunk('IEND', Buffer.alloc(0))
  ])
}

/** Pictures of one colour each that follow each other, without compression. */
export function gif(width, height, colours) {
  const le16 = (n) => Buffer.from([n & 255, n >> 8])
  // Starting over before the codes would need 9 bits keeps every code a byte.
  const codes = (colour) => {
    const all = Buffer.alloc(width * height + Math.ceil((width * height) / 126) + 1, colour)
    for (let at = 0; at < all.length - 1; at += 127) all[at] = 128
    all[all.length - 1] = 129
    const blocks = []
    for (let at = 0; at < all.length; at += 255) {
      const block = all.subarray(at, at + 255)
      blocks.push(Buffer.from([block.length]), block)
    }
    return Buffer.concat(blocks)
  }
  const palette = Buffer.alloc(128 * 3)
  colours.forEach((colour, i) => palette.set(colour, i * 3))
  return Buffer.concat([
    Buffer.from('GIF89a'),
    le16(width),
    le16(height),
    Buffer.from([0xf6, 0, 0]),
    palette,
    Buffer.from('\x21\xff\x0bNETSCAPE2.0\x03\x01\0\0\0', 'latin1'),
    ...colours.flatMap((_, i) => [
      Buffer.from([0x21, 0xf9, 4, 0, 10, 0, 0, 0, 0x2c, 0, 0, 0, 0]),
      le16(width),
      le16(height),
      Buffer.from([0, 7]),
      codes(i),
      Buffer.from([0])
    ]),
    Buffer.from([0x3b])
  ])
}

const psdHeader = (width, height) =>
  Buffer.concat([
    ...[Buffer.from('8BPS'), u16(1), Buffer.alloc(6), u16(3)],
    ...[u32(height), u32(width), u16(8), u16(3)]
  ])

/** A flat Photoshop file without compression. */
export function psd(width = 120, height = 90, colour = [200, 90, 60]) {
  const channels = colour.map((value) => Buffer.alloc(width * height, value))
  return Buffer.concat([psdHeader(width, height), u32(0), u32(0), u32(0), u16(0), ...channels])
}

/** One page that says "Hello". */
const helvetica = ['<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>']

export function pdf(text = '(Hello)', font = helvetica) {
  const page = `BT /F1 48 Tf 60 120 Td ${text} Tj ET`
  return pdfOf([
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
    '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>',
    `<< /Length ${page.length} >>\nstream\n${page}\nendstream`,
    ...font
  ])
}

function pdfOf(objects) {
  let file = '%PDF-1.4\n'
  const offsets = objects.map((body, i) => {
    const at = file.length
    file += `${i + 1} 0 obj\n${body}\nendobj\n`
    return at
  })
  const table = offsets.map((at) => `${String(at).padStart(10, '0')} 00000 n \n`).join('')
  const size = objects.length + 1
  file += `xref\n0 ${size}\n0000000000 65535 f \n${table}trailer\n<< /Size ${size} /Root 1 0 R >>\nstartxref\n${file.length}\n%%EOF`
  return Buffer.from(file, 'latin1')
}

/** Pages of 3 x 2 inches, each in one colour. `more` is added to what the file says about every page. */
export function colouredPdf(colours, more = '') {
  const pages = colours.map((colour, i) => {
    const drawing = `${colour.map((c) => c / 255).join(' ')} rg 0 0 216 144 re f`
    return [
      `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 216 144] /Contents ${4 + 2 * i} 0 R /Resources << >> ${more} >>`,
      `<< /Length ${drawing.length} >>\nstream\n${drawing}\nendstream`
    ]
  })
  const kids = pages.map((_, i) => `${3 + 2 * i} 0 R`).join(' ')
  return pdfOf([
    '<< /Type /Catalog /Pages 2 0 R >>',
    `<< /Type /Pages /Kids [${kids}] /Count ${pages.length} >>`,
    ...pages.flat()
  ])
}

/** As Japanese programs write it: the file only names the font, and the text is in Shift-JIS. */
export const japanesePdf = () =>
  pdf('<90bf8b818f912093fa967b8cea>', [
    '<< /Type /Font /Subtype /Type0 /BaseFont /HeiseiKakuGo-W5 /Encoding /90ms-RKSJ-H /DescendantFonts [6 0 R] >>',
    '<< /Type /Font /Subtype /CIDFontType0 /BaseFont /HeiseiKakuGo-W5 /CIDSystemInfo << /Registry (Adobe) /Ordering (Japan1) /Supplement 2 >> /DW 1000 /FontDescriptor 7 0 R >>',
    '<< /Type /FontDescriptor /FontName /HeiseiKakuGo-W5 /Flags 4 /FontBBox [0 -200 1000 900] /ItalicAngle 0 /Ascent 880 /Descent -120 /CapHeight 700 /StemV 80 >>'
  ])

/** One second of a tone. */
export function wav(seconds = 1) {
  const rate = 8000
  const samples = Buffer.alloc(rate * seconds * 2)
  for (let i = 0; i < rate * seconds; i++) samples.writeInt16LE(Math.round(Math.sin(i / 4) * 6000), i * 2)
  const header = Buffer.alloc(44)
  header.write('RIFF', 0)
  header.writeUInt32LE(36 + samples.length, 4)
  header.write('WAVEfmt ', 8)
  header.writeUInt32LE(16, 16)
  header.writeUInt16LE(1, 20)
  header.writeUInt16LE(1, 22)
  header.writeUInt32LE(rate, 24)
  header.writeUInt32LE(rate * 2, 28)
  header.writeUInt16LE(2, 32)
  header.writeUInt16LE(16, 34)
  header.write('data', 36)
  header.writeUInt32LE(samples.length, 40)
  return Buffer.concat([header, samples])
}

/**
 * A Photoshop file with layers of one colour each, from the bottom to the top. A layer has a `name`, a `colour` and an
 * `area` (left, top, right, bottom), and can be `hidden` or have an `effect`. A list is a group, and begins with its
 * name. `finished` is the colour of the picture that Photoshop stores beside them.
 */
export function layeredPsd(width, height, layers, finished = [255, 255, 255]) {
  const block = (key, data) => Buffer.concat([Buffer.from(`8BIM${key}`), u32(data.length), data])
  const kind = (n) => block('lsct', Buffer.concat([u32(n), Buffer.from('8BIMpass')]))
  // One value everywhere, packed row by row.
  const channel = (value, wide, high) => {
    const row = Buffer.concat(
      Array.from({ length: Math.ceil(wide / 128) }, (_, at) =>
        Buffer.from([(257 - Math.min(128, wide - at * 128)) & 255, value])
      )
    )
    return Buffer.concat([u16(1), ...Array(high).fill(u16(row.length)), ...Array(high).fill(row)])
  }
  const about = []
  const pixels = []
  const add = ({ name, colour = [0, 0, 0], area = [0, 0, 0, 0], hidden = false, effect }, more = []) => {
    const [left, top, right, bottom] = area
    const channels = [255, ...colour].map((value) => channel(value, right - left, bottom - top))
    const letters = Buffer.from(name, 'utf16le').swap16()
    const extra = Buffer.concat([
      u32(0),
      u32(0),
      Buffer.from([1, 63, 0, 0]),
      block('luni', Buffer.concat([u32(letters.length / 2), letters])),
      ...(effect ? [block('lfx2', Buffer.from(`${effect}\0\0\0\x0f\0\0\0\0enabbool\x01`, 'latin1'))] : []),
      ...more
    ])
    about.push(
      ...[top, left, bottom, right].map(u32),
      u16(4),
      ...channels.flatMap((data, at) => [u16((at + 0xffff) & 0xffff), u32(data.length)]),
      Buffer.from('8BIMnorm'),
      Buffer.from([255, 0, hidden ? 2 : 0, 0]),
      u32(extra.length),
      extra
    )
    pixels.push(...channels)
    return 1
  }
  const all = (list) =>
    list.reduce((count, layer) => {
      if (!Array.isArray(layer)) return count + add(layer)
      const [name, ...inside] = layer
      return count + add({ name: 'end' }, [kind(3)]) + all(inside) + add({ name }, [kind(1)])
    }, 0)
  const count = all(layers)
  const info = Buffer.concat([u16(count), ...about, ...pixels])
  const even = Buffer.concat([info, Buffer.alloc(info.length % 2)])
  return Buffer.concat([
    psdHeader(width, height),
    u32(0),
    u32(0),
    u32(even.length + 4),
    u32(even.length),
    even,
    // The rows of all channels, and before them how long they are.
    (() => {
      const [first, ...others] = finished.map((value) => channel(value, width, height).subarray(2))
      const lengths = (data) => data.subarray(0, height * 2)
      const rows = (data) => data.subarray(height * 2)
      const every = [first, ...others]
      return Buffer.concat([u16(1), ...every.map(lengths), ...every.map(rows)])
    })()
  ])
}

/** Reads a PNG with 8 bits for each colour, to look at single pixels of it. */
export function readPng(file) {
  const [width, height] = [file.readUInt32BE(16), file.readUInt32BE(20)]
  const size = { 2: 3, 6: 4 }[file[25]]
  const parts = []
  for (let at = 8; at < file.length; at += 12 + file.readUInt32BE(at)) {
    if (file.toString('latin1', at + 4, at + 8) === 'IDAT') {
      parts.push(file.subarray(at + 8, at + 8 + file.readUInt32BE(at)))
    }
  }
  const packed = zlib.inflateSync(Buffer.concat(parts))
  const row = width * size
  const all = Buffer.alloc(row * height)
  for (let y = 0; y < height; y++) {
    const filter = packed[y * (row + 1)]
    for (let x = 0; x < row; x++) {
      const at = y * row + x
      const left = x < size ? 0 : all[at - size]
      const up = y === 0 ? 0 : all[at - row]
      const corner = x < size || y === 0 ? 0 : all[at - row - size]
      const nearest = [left, up, corner]
        .map((v) => [Math.abs(left + up - corner - v), v])
        .reduce((best, next) => (next[0] < best[0] ? next : best))[1]
      const guess = [0, left, up, (left + up) >> 1, nearest][filter]
      all[at] = packed[y * (row + 1) + 1 + x] + guess
    }
  }
  return {
    width,
    height,
    /** The colour at a place, which is given from 0 to 1. */
    at: (x, y) => {
      const from = Math.floor(y * height) * row + Math.floor(x * width) * size
      return [...all.subarray(from, from + size)]
    }
  }
}
