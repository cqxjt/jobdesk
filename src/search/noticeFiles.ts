import workerUrl from 'pdfjs-dist/build/pdf.worker.min.mjs?url'
import { rpc } from '../data'
import { textLimit } from './noticeText'

export type NoticeAttachment =
  | { kind: 'pdf'; pages: string[]; expected_pages: number; cells?: PdfCell[][] }
  | { kind: 'xlsx' | 'docx'; data: string }
  | { kind: 'txt' | 'tsv' | 'csv'; text: string }
type ReadNotice = { text: string; hint: string; csv?: boolean; attachment: NoticeAttachment }
const manual = '图片、扫描件或陌生格式请人工核对，在原文框粘贴文字或手动添加岗位。'
const tooLarge = '内容过多，请分段粘贴或拆分附件。'

function decode(bytes: Uint8Array) {
  const bom = bytes[0] * 256 + bytes[1]
  const encoding = bom === 0xfffe ? 'utf-16le' : bom === 0xfeff ? 'utf-16be' : 'utf-8'
  try {
    return new TextDecoder(encoding, { fatal: true }).decode(bytes)
  } catch {
    return new TextDecoder('gb18030', { fatal: true }).decode(bytes)
  }
}

function base64(bytes: Uint8Array) {
  const chunks: string[] = []
  for (let i = 0; i < bytes.length; i += 0x4000)
    chunks.push(String.fromCharCode(...bytes.subarray(i, i + 0x4000)))
  return btoa(chunks.join(''))
}

type PdfCell = { x: number; y: number; width: number; text: string }

// Some spreadsheet PDFs paint complete rows in reading order, with centred, wrapped
// labels. Segment that stream before sorting by baseline. Reject ambiguous layouts.
function numberedRows(cells: PdfCell[]) {
  const label = (c: PdfCell) => c.text.replace(/\s/g, '')
  const serial = cells.find(c => /^(序号|编号)$/.test(label(c)))
  if (!serial) return
  const headings = cells.filter(c => Math.abs(c.y - serial.y) < 18)
  const unit = headings.find(c => /^(单位名称|用人单位|招聘单位|部门名称|部门|单位)$/.test(label(c)))
  const title = headings.find(c => /^(岗位名称|招聘岗位|岗位类型|职位名称|岗位|职位)$/.test(label(c)))
  const count = headings.find(c => /^(招聘人数|招聘数量|数量|人数|名额)$/.test(label(c)))
  if (!unit || !title || !count || !(serial.x < unit.x && unit.x < title.x && title.x < count.x)) return
  const centre = (c: PdfCell) => c.x + c.width / 2
  const edge = (a: PdfCell, b: PdfCell) => (a.x + a.width + b.x) / 2
  const first = edge(serial, unit), second = edge(unit, title), third = edge(title, count)
  const body = cells.filter(c => c.y < serial.y - 14)
  const anchors: number[] = []
  body.forEach((c, i) => {
    if (centre(c) < first && /^\d{1,5}$/.test(label(c))) anchors.push(i)
  })
  if (!anchors.length || anchors.length > 1000 || anchors[0] !== 0) return
  const rows: string[] = []
  for (let i = 0; i < anchors.length; i++) {
    const id = body[anchors[i]]
    const previous = body[anchors[i - 1]]
    if (i && (+id.text !== +previous.text + 1 || id.y >= previous.y)) return
    const row = body.slice(anchors[i] + 1, anchors[i + 1])
    const columns = ['', '', '', '']
    let last = 0
    for (const c of row) {
      const x = centre(c)
      if (x < first) return
      const col = x < second ? 0 : x < third ? 1 : x <= count.x + count.width + 3 ? 2 : 3
      if (col < last) return
      columns[col] += c.text.trim()
      last = col
    }
    const [org, role, seats, jd] = columns
    if (!org || org.length > 80 || !role || role.length > 60 || !/^\d+人?$/.test(seats) || jd.length < 4) return
    rows.push([id.text, org, role, seats, jd].join('\t'))
  }
  return { rows, first: +body[anchors[0]].text }
}

async function pdfText(data: Uint8Array, signal: AbortSignal): Promise<ReadNotice> {
  const lib = await import('pdfjs-dist')
  signal.throwIfAborted()
  lib.GlobalWorkerOptions.workerSrc = workerUrl
  const assets = new URL('/pdf/', location.href).href
  const loader = lib.getDocument({
    data,
    enableXfa: false,
    stopAtErrors: true,
    useSystemFonts: true,
    maxImageSize: 16000000,
    cMapUrl: assets + 'cmaps/',
    cMapPacked: true,
    standardFontDataUrl: assets + 'standard_fonts/',
    wasmUrl: assets + 'wasm/',
    iccUrl: assets + 'iccs/',
  })
  const destroy = () => {
    void loader.destroy().catch(() => {})
  }
  signal.addEventListener('abort', destroy, { once: true })
  let warning = ''
  const timer = window.setTimeout(() => {
    warning = 'PDF 读取超时，请拆分文件或粘贴文字。'
    destroy()
  }, 30000)
  loader.onPassword = () => {
    warning = '请在本机解锁 PDF 后重试。'
    destroy()
  }
  try {
    const doc = await loader.promise
    if (doc.numPages > 60) throw 'PDF 超过 60 页，请拆分文件。'
    const lines: string[] = []
    const attachment: NoticeAttachment = { kind: 'pdf', pages: [], expected_pages: doc.numPages, cells: [] }
    const records: string[] = []
    let consistent = true, next = 1, heading = ''
    let blank = 0,
      length = 0,
      count = 0
    for (let i = 1; i <= doc.numPages; i++) {
      const start = lines.length
      signal.throwIfAborted()
      const page = await doc.getPage(i)
      const content = await page.getTextContent()
      const cells: PdfCell[] = []
      for (const item of content.items) {
        if (!('str' in item) || !item.str.trim()) continue
        length += item.str.length
        if (length > textLimit || ++count > 100000) throw tooLarge
        const x = item.transform[4], y = item.transform[5]
        if (![x, y, item.width].every(Number.isFinite)) throw 'PDF 文字坐标无效，请对照原件手动核实。'
        cells.push({ x, y, width: item.width, text: item.str })
      }
      // The local evidence reader needs content-stream order, including empty pages.
      // Sorting the display copy below must not reorder these cell references.
      attachment.cells?.push(cells.slice())
      if (!cells.length) blank++
      const table = numberedRows(cells)
      if (!table || table.first !== next) consistent = false
      else {
        records.push(...table.rows)
        next += table.rows.length
      }
      // PDF text may arrive in column order. Group nearby baselines before sorting left to right.
      cells.sort((a, b) => b.y - a.y)
      for (let a = 0; a < cells.length; ) {
        let b = a + 1
        while (b < cells.length && cells[a].y - cells[b].y < 3) b++
        const parts = cells.slice(a, b).sort((l, r) => l.x - r.x)
        let line = '',
          edge = 0
        for (const part of parts) {
          const gap = part.x - edge
          line += (line && gap > 9 ? '\t' : line && gap > 2 ? ' ' : '') + part.text
          edge = part.x + part.width
        }
        if (i === 1 && !heading && /招聘|岗位表/.test(line) && !line.includes('\t')) heading = line
        lines.push(line)
        a = b
      }
      // Preserve original page boundaries (including blank pages). Reconstructed
      // cross-line preview rows are never sent as the source of a PDF quotation.
      attachment.pages.push(lines.slice(start).join('\n'))
      page.cleanup()
    }
    if (!lines.length) throw manual
    if (consistent && records.length) {
      const employer = heading.match(/^([^\s，。]{2,60}?(?:大学|学院|公司|集团|研究院))(?=\s*(?:20\d\d|公开招聘|招聘))/)?.[1]
      return {
        attachment,
        text: [heading, '序号\t单位名称\t岗位名称\t招聘人数\t招聘要求', ...records.map(row => {
          const fields = row.split('\t')
          if (employer && !fields[1].includes(employer)) fields[1] = employer + ' · ' + fields[1]
          return fields.join('\t')
        })].join('\n'),
        hint: '已按连续序号合并 PDF 跨行文字。单位、岗位、人数和要求须对照原件逐岗确认。',
      }
    }
    return {
      attachment,
      text: lines.map(line => line.replace(/\t/g, ' ')).join('\n'),
      hint: (blank ? blank + ' 页没有文字，请人工核查。' : '') + 'PDF 表格列或序号未能可靠对齐，已停用批量选择，请对照原件逐岗校正。',
    }
  } catch (error) {
    throw warning || (typeof error === 'string' ? error : 'PDF 无法读取，请检查文件或改用文字。')
  } finally {
    window.clearTimeout(timer)
    signal.removeEventListener('abort', destroy)
    destroy()
  }
}

export async function readNotice(file: File, signal: AbortSignal): Promise<ReadNotice> {
  const kind = file.name.split('.').pop()?.toLowerCase() || ''
  if (!file.size) throw '附件为空，请重新选择。'
  if (/^(doc|xls|docm|xlsm)$/.test(kind)) throw '请另存为 DOCX、XLSX 或 CSV，再导入岗位表。'
  if (!['docx', 'xlsx', 'csv', 'tsv', 'txt', 'pdf'].includes(kind)) throw manual
  const max = kind === 'pdf' ? 16 : kind === 'docx' || kind === 'xlsx' ? 8 : 2
  if (file.size > max * 1024 * 1024) throw '该格式上限为 ' + max + ' MB，请拆分后再试。'
  const bytes = new Uint8Array(await file.arrayBuffer())
  signal.throwIfAborted()
  if (kind === 'pdf') return pdfText(bytes, signal)
  if (kind === 'docx' || kind === 'xlsx') {
    const attachment: NoticeAttachment = { kind, data: base64(bytes) }
    const result = await rpc<{ text: string; skipped: boolean }>('search_notice_parse', attachment)
    return {
      attachment,
      text: result.text,
      hint:
        (result.skipped ? '已略过图片、公式或隐藏行。' : '') +
        (kind === 'xlsx' ? '请核对工作表、合并单元格及日期。' : '请核对表格位置与分段。'),
    }
  }
  const text = decode(bytes)
  return { text, hint: '', csv: kind !== 'txt', attachment: { kind: kind === 'csv' || kind === 'tsv' ? kind : 'txt', text } }
}
