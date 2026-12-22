import { useEffect, useRef, useState } from 'react'
import { ArrowDownToLine, ChevronLeft, ChevronRight, FileWarning, Minus, Plus } from 'lucide-react'
import { rpc, type Doc } from './data'
import { Button, Empty, IconButton, Spinner, useDesk } from './shared'
import type { PDFDocumentProxy } from 'pdfjs-dist'
import workerUrl from 'pdfjs-dist/build/pdf.worker.min.mjs?url'

type PreviewData = { kind: 'docx'; text: string } | { kind: 'pdf'; data: string }
export function Preview({ file, onComplete }: { file: Doc; onComplete?: () => void }) {
  const a = useDesk()
  const [text, setText] = useState('')
  const [pdf, setPdf] = useState<PDFDocumentProxy | null>(null)
  const [error, setError] = useState('')
  const [page, setPage] = useState(1)
  const [zoom, setZoom] = useState(1)
  const [painting, paint] = useState(true)
  const canvas = useRef<HTMLCanvasElement>(null)
  const seen = useRef(new Set<number>())
  const callback = useRef(onComplete)
  callback.current = onComplete
  useEffect(() => {
    let stale = false
    let cancel = () => {}
    setText('')
    setError('')
    setPdf(null)
    setPage(1)
    setZoom(1)
    seen.current.clear()
    ;(async () => {
      const filedata = await rpc<PreviewData>('preview', { id: file.id })
      if (stale) return
      if (filedata.kind === 'docx') {
        const value = filedata.text.trim()
        if (!value) throw '该文档没有可预览的正文，请导出后用 Word 核实。'
        setText(value)
        callback.current?.()
        return
      }
      const lib = await import('pdfjs-dist')
      if (stale) return
      lib.GlobalWorkerOptions.workerSrc = workerUrl
      const bin = atob(filedata.data)
      const data = new Uint8Array(bin.length)
      for (let n = 0; n < bin.length; n++) data[n] = bin.charCodeAt(n)
      const resources = new URL('/pdf/', location.href).href
      const config = {
        data,
        isEvalSupported: false,
        enableXfa: false,
        useSystemFonts: true,
        stopAtErrors: true,
        maxImageSize: 24000000,
        cMapUrl: resources + 'cmaps/',
        cMapPacked: true,
        standardFontDataUrl: resources + 'standard_fonts/',
        wasmUrl: resources + 'wasm/',
        iccUrl: resources + 'iccs/',
      }
      const load = lib.getDocument(config)
      load.onPassword = () => {
        setError('受密码保护的 PDF 需要先在本机解锁。')
        void load.destroy()
      }
      cancel = () => {
        void load.destroy().catch(() => {})
      }
      const doc = await load.promise
      if (!stale) {
        paint(true)
        setPdf(doc)
      }
    })().catch((e) => {
      if (!stale)
        setError(
          (prev) => prev || (typeof e === 'string' ? e : '预览未能读取此文件。请导出后用本机软件查看。'),
        )
    })
    return () => {
      stale = true
      cancel()
    }
  }, [file.id])
  useEffect(() => {
    if (!pdf || !canvas.current) return
    let stale = false
    let stop = () => {}
    const panel = canvas.current
    paint(true)
    ;(async () => {
      const sheet = await pdf.getPage(page)
      if (stale) return
      const dim = sheet.getViewport({ scale: 1 })
      const target = Math.min(
        2300,
        Math.max(1100, panel.clientWidth * (window.devicePixelRatio || 1) * 1.7),
      )
      const scale = Math.min(4, Math.sqrt(7000000 / (dim.width * dim.height)), target / dim.width)
      const vp = sheet.getViewport({ scale })
      if (!Number.isFinite(scale) || vp.width < 1 || vp.height < 1 || vp.height > 14000)
        throw new Error()
      const scratch = document.createElement('canvas')
      scratch.width = Math.ceil(vp.width)
      scratch.height = Math.ceil(vp.height)
      const render = sheet.render({ canvas: scratch, viewport: vp, background: 'white' })
      stop = () => render.cancel()
      await render.promise
      if (stale) return
      panel.width = scratch.width
      panel.height = scratch.height
      const ctx = panel.getContext('2d')
      if (!ctx) throw new Error()
      ctx.drawImage(scratch, 0, 0)
      scratch.width = scratch.height = 0
      panel.parentElement?.scrollTo(0, 0)
      paint(false)
      seen.current.add(page)
      if (seen.current.size === pdf.numPages) callback.current?.()
    })().catch(() => {
      if (!stale) setError('此页无法绘制。请导出后核实。')
    })
    return () => {
      stale = true
      stop()
    }
  }, [pdf, page, zoom])
  if (error)
    return (
      <Empty title="文件预览受限" desc={error} icon={FileWarning}>
        <Button icon={ArrowDownToLine} onClick={() => a.call('export', { id: file.id }, '已导出副本')}>
          导出未加密副本
        </Button>
      </Empty>
    )
  if (!pdf && !text) return <Spinner text="正在校验并读取简历" />
  if (text)
    return (
      <div className="word-preview">
        <div className="preview-bar">
          <b>Word 正文预览</b>
          <small>图片和排版以文件为准</small>
        </div>
        <div className="word-sheet">
          {text
            .split(/\r?\n/)
            .map(
              (p, n) =>
                p.trim() &&
                (!n ? (
                  <strong key={n}>{p}</strong>
                ) : p.length < 19 &&
                  /教育背景|项目经历|技能与证书|校园经历|沟通与实践|其他信息|求职意向/.test(p) ? (
                  <h3 key={n}>{p}</h3>
                ) : (
                  <p key={n}>{p}</p>
                )),
            )}
        </div>
      </div>
    )
  return (
    <div className="pdf-preview">
      <div className="preview-bar">
        <div className="row">
          <IconButton
            icon={ChevronLeft}
            title="上一页"
            disabled={painting || page <= 1}
            onClick={() => {
              paint(true)
              setPage((x) => x - 1)
            }}
          />
          <span>
            {page} / {pdf?.numPages} 页
          </span>
          <IconButton
            icon={ChevronRight}
            title="下一页"
            disabled={painting || page >= (pdf?.numPages || 0)}
            onClick={() => {
              paint(true)
              setPage((x) => x + 1)
            }}
          />
        </div>
        <div className="row">
          <IconButton
            title="缩小"
            icon={Minus}
            disabled={zoom <= 0.8}
            onClick={() => setZoom((z) => z - 0.2)}
          />
          <span>{Math.round(zoom * 100)}%</span>
          <IconButton
            title="放大"
            icon={Plus}
            disabled={zoom >= 1.99}
            onClick={() => setZoom((z) => z + 0.2)}
          />
        </div>
      </div>
      <div className="paper">
        <canvas
          aria-label={'PDF 第 ' + page + ' 页'}
          ref={canvas}
          style={{ width: Math.round(zoom * 100) + '%', opacity: painting ? 0.28 : 1 }}
        />
        {painting && <Spinner text="正在绘制页面" />}
      </div>
    </div>
  )
}
