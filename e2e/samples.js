/** Small valid files, so that the tests need nothing from outside. */

import zlib from 'node:zlib'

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

/** A flat Photoshop file without compression. */
export function psd(width = 120, height = 90, colour = [200, 90, 60]) {
  const header = Buffer.concat([
    Buffer.from('8BPS'),
    u16(1),
    Buffer.alloc(6),
    u16(3),
    u32(height),
    u32(width),
    u16(8),
    u16(3)
  ])
  const channels = colour.map((value) => Buffer.alloc(width * height, value))
  return Buffer.concat([header, u32(0), u32(0), u32(0), u16(0), ...channels])
}

/** One page that says "Hello". */
const helvetica = ['<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>']

export function pdf(text = '(Hello)', font = helvetica) {
  const page = `BT /F1 48 Tf 60 120 Td ${text} Tj ET`
  const objects = [
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
    '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>',
    `<< /Length ${page.length} >>\nstream\n${page}\nendstream`,
    ...font
  ]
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
