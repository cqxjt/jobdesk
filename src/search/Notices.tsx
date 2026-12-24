import { useEffect, useMemo, useRef, useState } from 'react'
import { Check, ChevronLeft, ChevronRight, FileText, FileUp, Plus, Trash2 } from 'lucide-react'
import { rpc } from '../data'
import { Button, CheckBox, Field, IconButton, Notice, Section } from '../shared'
import { readNotice, type NoticeAttachment } from './noticeFiles'
import { NoticeOverview, RowEvidence, type NoticeDraft, type NoticeReport } from './NoticeEvidence'
import {
  asDeadline,
  emptyRow,
  extractNotice,
  publicPage,
  rowIssue,
  textLimit,
} from './noticeText'
import './notices.css'

type Line = { data: NoticeDraft; chosen: boolean }
type Receipt = { added: number; changed: number; unchanged: number }
const pageSize = 8
const blank = (data: NoticeDraft): Line => ({ data, chosen: false })
const problem = (e: unknown) => (typeof e === 'string' ? e : '未能完成操作，请检查文件或粘贴文字重试。')
const sample =
  '粘贴央国企、高校公告正文，或复制含表头的岗位表。\n企业名称\t岗位名称\t工作地点\t岗位要求\t截止日期'
const fields = [
  ['company', '企业 / 单位', '填写实际用人单位', 120],
  ['title', '岗位名称', '按公告原文填写', 160],
  ['city', '工作地点', '可留空', 350],
  ['deadline', '截止日期', 'YYYY-MM-DD 或含时分秒', 64],
] as const

export function Notices({ refresh }: { refresh: () => void }) {
  const [raw, setRaw] = useState('')
  const [parsed, setParsed] = useState('')
  const [name, setName] = useState('')
  const [url, setUrl] = useState('')
  const [rows, setRows] = useState<Line[]>([])
  const [active, setActive] = useState(0)
  const [confirmed, setConfirmed] = useState(false)
  const [single, setSingle] = useState(false)
  const [attachment, setAttachment] = useState<NoticeAttachment>()
  const [mother, setMother] = useState('')
  const [required, setRequired] = useState(false)
  const [report, setReport] = useState<NoticeReport>()
  const [busy, setBusy] = useState('')
  const [hint, setHint] = useState('')
  const [error, setError] = useState('')
  const [receipt, setReceipt] = useState('')
  const file = useRef<HTMLInputElement>(null)
  const reading = useRef<AbortController | null>(null)
  const saving = useRef(false)
  const suggested = useRef({ name: '', url: '' })
  useEffect(() => () => reading.current?.abort(), [])

  const page = publicPage(url)
  const notice = {
    text: attachment ? mother : raw,
    ...(attachment ? { attachments: [attachment] } : {}),
    ...(required ? { attachment_required: true } : {}),
  }
  const start = Math.floor(active / pageSize) * pageSize
  const current = rows[active]?.data
  const stale = raw !== parsed
  const issues = useMemo(
    () => rows.map((r) => (r.data.code?.length ?? 0) > 96 ? '编号过长' : rowIssue(r.data, page)),
    [rows, page],
  )
  const selected = rows.filter((r) => r.chosen)
  const bad = rows.findIndex((r, i) => r.chosen && !!issues[i])
  const invalidName = !name.trim() || /[@\r\n\0]/.test(name) || Array.from(name.trim()).length > 96
  const block = single && selected.length > 1 ? 'PDF 需逐岗校正，每次只可确认一行。' : stale
    ? '原文已更改，请重新识别。'
    : invalidName
      ? '请填写公开来源名称。'
      : !page
        ? '请填写公开 HTTPS 公告网页，不含登录参数、附件链接或 #。'
        : bad >= 0
          ? '第 ' + (bad + 1) + ' 行' + issues[bad] + '。'
          : !selected.length
            ? '勾选本次要导入的岗位。'
            : selected.length > 100
              ? '每批最多 100 条。'
              : ''

  function changed() {
    setConfirmed(false)
    setError('')
    setReceipt('')
  }

  function originalChanged() {
    changed()
    setReport(undefined)
  }

  async function inspect() {
    if (busy || !page || invalidName || !raw.trim() || stale) return
    originalChanged()
    setBusy('正在本机核对原文和附件…')
    try {
      const result = await rpc<NoticeReport>('search_notice_evidence', { url: page, company: name.trim(), ...notice })
      setReport(result)
    } catch (e) {
      setError(problem(e) + ' 无法定位原文，已保留当前编辑稿。')
    } finally {
      setBusy('')
    }
  }

  function replaceRows() {
    if (!report?.rows.length || report.rows.length > 1000) return
    changed()
    setActive(0)
    setRows(report.rows.map((r) => blank({
      ...emptyRow, company: r.company, title: r.title, city: r.city, jd: r.jd, code: r.code || '',
    })))
    setHint('已按原文行重建编辑稿，未自动勾选。请逐行核对实际用人单位、截止日期及要求。')
  }

  function preview(text: string, note = '', csv = false, file?: NoticeAttachment) {
    changed()
    try {
      const result = extractNotice(text, csv)
      const pdf = file?.kind === 'pdf'
      setSingle(pdf)
      if (pdf) result.url = ''
      const newFile = !!file && file !== attachment
      const retainText = newFile && !attachment && !!raw.trim()
      const replace = newFile && !retainText && !!(parsed || rows.length)
      setReport(undefined)
      setAttachment(file)
      if (newFile) {
        setMother(retainText ? raw : '')
        if (replace) setRequired(false)
      }
      if (!name || replace || (!retainText && name === suggested.current.name)) setName(result.name)
      if (!url || replace || (!retainText && url === suggested.current.url)) setUrl(result.url)
      suggested.current = { name: result.name, url: result.url }
      setRaw(text)
      setParsed(text)
      setActive(0)
      setRows(result.rows.map(blank))
      setHint(
        [
          note,
          result.table
            ? '已按表格拆分，请核对空白列和合并行。'
            : result.rows[0].title
              ? '已按岗位分段，请对照原文。'
              : '未识别岗位名，原文已放入首行，请手动分岗。',
        ]
          .filter(Boolean)
          .join(' '),
      )
    } catch (e) {
      setError(problem(e))
    }
  }

  async function openFile(chosen: File) {
    if (busy || reading.current || saving.current) return
    const controller = new AbortController()
    reading.current = controller
    changed()
    setBusy('正在本机读取附件…')
    try {
      const result = await readNotice(chosen, controller.signal)
      if (!controller.signal.aborted) preview(result.text, result.hint, result.csv, result.attachment)
    } catch (e) {
      if (!controller.signal.aborted) setError(problem(e) + (rows.length ? ' 已保留上次预览。' : ''))
    } finally {
      reading.current = null
      if (!controller.signal.aborted) setBusy('')
    }
  }

  function patch(key: keyof NoticeDraft, value: string) {
    changed()
    setRows((prev) => prev.map((r, i) => (i === active ? { ...r, data: { ...r.data, [key]: value } } : r)))
  }

  function choose(index: number, chosen: boolean) {
    if (chosen && selected.length >= 100) {
      setError('本次已选 100 行，请分批导入。')
      return
    }
    changed()
    setActive(index)
    setRows((prev) => prev.map((r, i) => (i === index ? { ...r, chosen } : single ? blank(r.data) : r)))
  }

  function add() {
    changed()
    setActive(rows.length)
    setRows([...rows, blank({ ...emptyRow, company: current?.company || '' })])
  }

  function clear() {
    changed()
    suggested.current = { name: '', url: '' }
    setSingle(false)
    setReport(undefined)
    setAttachment(undefined)
    setMother('')
    setRequired(false)
    setRaw('')
    setParsed('')
    setName('')
    setUrl('')
    setHint('')
    setActive(0)
    setRows([])
  }

  async function capture() {
    if (!confirmed || block || busy || saving.current) return
    saving.current = true
    setBusy('正在写入本地搜索库…')
    setError('')
    setConfirmed(false)
    try {
      const items = selected.map(({ data: r }) => {
        const deadline = asDeadline(r.deadline)
        return {
          company: r.company.trim(),
          title: r.title.trim(),
          city: r.city.trim(),
          jd: r.jd.trim(),
          source: page,
          ...(r.code?.trim() ? { code: r.code.trim() } : {}),
          ...(deadline ? { deadline } : {}),
        }
      })
      const keys = new Set(items.map((i) => JSON.stringify([i.company, i.title, i.city])))
      if (keys.size !== items.length)
        throw '本批有企业、岗位、地点相同的记录，请对照原文合并或区分岗位后再选。'
      const result = await rpc<Receipt>('search_capture', {
        kind: 'notice',
        name: name.trim(),
        url: page,
        items,
        confirmed: true,
        ...(raw.trim() || required || attachment ? { notice } : {}),
      })
      setRows(rows.filter((r) => !r.chosen))
      setActive(0)
      setReceipt(
        '已录入搜索库 · 新增 ' + result.added + ' · 变更 ' + result.changed + ' · 未变化 ' + result.unchanged,
      )
      refresh()
    } catch (e) {
      setError(problem(e))
    } finally {
      saving.current = false
      setBusy('')
    }
  }

  return (
    <section className="sc-notices card" aria-label="公告导入" aria-busy={!!busy}>
      <fieldset disabled={!!busy}>
        <Section title="公告与岗位表">
          <div className="nt-actions">
            <input
              hidden
              type="file"
              ref={file}
              aria-label="选择公告附件"
              accept=".txt,.csv,.tsv,.pdf,.docx,.xlsx,.doc,.xls,image/*"
              onChange={(e) => {
                const f = e.currentTarget.files?.[0]
                e.currentTarget.value = ''
                if (f) void openFile(f)
              }}
            />
            <Button small icon={FileUp} onClick={() => file.current?.click()}>
              {raw.trim() && !attachment ? '保留正文并选择附件' : '选择附件'}
            </Button>
            <Button
              small
              kind="soft"
              icon={FileText}
              disabled={!raw.trim()}
              onClick={() => preview(raw, '', attachment?.kind === 'csv', attachment)}
            >
              {rows.length ? '重新识别' : '提取岗位'}
            </Button>
            <Button small disabled={!page || invalidName || !raw.trim() || stale} onClick={inspect}>
              核对原文证据
            </Button>
            <Button small kind="text" onClick={clear} disabled={!raw && !rows.length && !url && !name}>
              清空
            </Button>
          </div>
        </Section>
        <small>
          TXT、CSV、TSV 上限 2 MB，DOCX、XLSX 上限 8 MB，PDF 上限 16 MB。仅本机读取，图片请手动录入。
        </small>
        <div className="nt-input">
          <Field
            label={attachment ? '附件文本预览' : '公告原文'}
            help={
              rows.length ? '重新识别或读取新附件会替换编辑稿。切换公告请先清空。' : '可直接粘贴 Excel 表格，建议保留表头。'
            }
          >
            <textarea
              value={raw}
              readOnly={!!attachment}
              placeholder={sample}
              rows={5}
              spellCheck={false}
              onChange={(e) => {
                originalChanged()
                setRaw(e.currentTarget.value)
                setHint('')
                if (e.currentTarget.value.length > textLimit) setError('原文超过 50 万字，请分段处理。')
              }}
            />
          </Field>
          <div className="nt-source">
            <Field label="来源名称">
              <input
                value={name}
                maxLength={96}
                placeholder="如某高校就业网 · 春季双选会"
                onChange={(e) => {
                  originalChanged()
                  setName(e.currentTarget.value)
                }}
              />
            </Field>
            <Field label="官方公告网页" help="同一批岗位共用一个公开网页，请核对域名。">
              <input
                value={url}
                type="url"
                maxLength={2500}
                spellCheck={false}
                placeholder="https://…"
                onChange={(e) => {
                  originalChanged()
                  setUrl(e.currentTarget.value)
                }}
              />
            </Field>
          </div>
        </div>
        {attachment && (
          <Field label="母公告原文" help="统一条件与附件岗位行分开核对。附件仅在本机解析，编辑岗位请使用下方逐行预览。">
            <textarea rows={3} value={mother} maxLength={textLimit} spellCheck={false}
              onChange={(e) => { originalChanged(); setMother(e.currentTarget.value) }} />
          </Field>
        )}
        <div className="nt-actions">
          <CheckBox checked={required} onChange={(e) => { originalChanged(); setRequired(e.currentTarget.checked) }}>
            核对本公告必须阅读附件
          </CheckBox>
          <small>填入来源、公告网页并提取岗位后，可在本机核对原文证据。</small>
        </div>
        {report && (
          <>
            <NoticeOverview report={report} />
            {!!report.rows.length && (
              <details className="sq-review">
                <summary>按定位结果重新拆行</summary>
                <small>将替换当前编辑稿、手填日期和勾选项。公告与附件原文保留。</small>
                <Button small disabled={report.rows.length > 1000} onClick={replaceRows}>替换为原文 {report.rows.length} 行</Button>
              </details>
            )}
          </>
        )}
        {hint && <small>{hint}</small>}
        {single && <Notice variant="warn">PDF 可能存在错列。请对照原件校正当前行，每次仅可导入一个岗位。另贴公告请先清空。</Notice>}
        <div role="status" aria-live="polite">
          {busy && <Notice>{busy}</Notice>}
          {error && <Notice variant="warn">{error}</Notice>}
          {receipt && <Notice>{receipt}</Notice>}
        </div>
        <div className="nt-review">
          <Section title="核对岗位" num={rows.length}>
            <div className="nt-actions">
              {!!rows.length && (
                <>
                  <Button
                    small
                    kind="text"
                    disabled={single || stale || !page || selected.length >= 100}
                    onClick={() => {
                      changed()
                      let remaining = 100 - selected.length
                      setRows(
                        rows.map((r, i) =>
                          !r.chosen && !issues[i] && remaining-- > 0 ? { ...r, chosen: true } : r,
                        ),
                      )
                    }}
                  >
                    勾选格式合规项
                  </Button>
                  <Button
                    small
                    kind="text"
                    disabled={!selected.length}
                    onClick={() => {
                      changed()
                      setRows(rows.map((r) => blank(r.data)))
                    }}
                  >
                    取消勾选
                  </Button>
                </>
              )}
              <Button small icon={Plus} disabled={stale || rows.length >= 1000} onClick={add}>
                手动添加
              </Button>
            </div>
          </Section>
          {!rows.length && (
            <small>{receipt ? '本批核对完毕。' : '提取后逐行编辑并勾选，或直接添加一行。'}</small>
          )}
          {current && (
            <>
              <div className="nt-columns">
                <div className="nt-list">
                  <div className="nt-labels">
                    <span>选</span>
                    <span>岗位 / 单位</span>
                    <span>核对情况</span>
                  </div>
                  {rows.slice(start, start + pageSize).map(({ data, chosen }, n) => {
                    const i = start + n
                    return (
                      <div key={i} className={'nt-line' + (i === active ? ' current' : '')}>
                        <input
                          type="checkbox"
                          checked={chosen}
                          aria-label={'勾选第 ' + (i + 1) + ' 行'}
                          onChange={(e) => choose(i, e.currentTarget.checked)}
                        />
                        <button type="button" aria-pressed={i === active} onClick={() => setActive(i)}>
                          <span>
                            <b>
                              {i + 1}. {data.title || '待填岗位'}
                            </b>
                            <small>
                              {data.company || '待填企业'}
                              {data.city && ' · ' + data.city}
                            </small>
                          </span>
                          <span className={issues[i] ? 'nt-warn' : 'nt-good'}>{issues[i] || (single ? '待逐行核对' : '格式可用')}</span>
                        </button>
                      </div>
                    )
                  })}
                  {rows.length > pageSize && (
                    <div className="nt-pages">
                      <IconButton
                        icon={ChevronLeft}
                        title="上一页"
                        disabled={!start}
                        onClick={() => setActive(start - pageSize)}
                      />
                      {start + 1}–{Math.min(start + pageSize, rows.length)} / {rows.length}
                      <IconButton
                        icon={ChevronRight}
                        title="下一页"
                        disabled={start + pageSize >= rows.length}
                        onClick={() => setActive(start + pageSize)}
                      />
                    </div>
                  )}
                </div>
                <div className="nt-editor">
                  <div className="nt-bar">
                    <strong>编辑第 {active + 1} 行</strong>
                    <div className="nt-actions">
                      <Button
                        small
                        kind="text"
                        disabled={!current.company.trim() || !rows.some((r) => !r.data.company.trim())}
                        onClick={() => {
                          changed()
                          setRows(
                            rows.map((r) =>
                              r.data.company.trim()
                                ? r
                                : { ...r, data: { ...r.data, company: current.company.trim() } },
                            ),
                          )
                        }}
                      >
                        补齐空白企业
                      </Button>
                      <IconButton
                        title="移除此行"
                        icon={Trash2}
                        onClick={() => {
                          changed()
                          setRows(rows.filter((_, i) => i !== active))
                          setActive(Math.max(0, Math.min(active, rows.length - 2)))
                        }}
                      />
                    </div>
                  </div>
                  {report && <RowEvidence report={report} draft={current} />}
                  <div className="nt-fields">
                    {fields.map(([key, label, placeholder, limit]) => (
                      <Field label={label} key={key}>
                        <input
                          value={current[key]}
                          maxLength={limit}
                          placeholder={placeholder}
                          onChange={(e) => patch(key, e.currentTarget.value)}
                        />
                      </Field>
                    ))}
                    <Field label="岗位编号" help="仅用于公告原文定位，同名岗位请核对。">
                      <input
                        value={current.code || ''}
                        maxLength={96}
                        onChange={(e) => patch('code', e.currentTarget.value)}
                      />
                    </Field>
                  </div>
                  <Field label="招聘要求 / 岗位原文" help="至少 4 字，最多 18000 字。请去掉个人联系方式。">
                    <textarea
                      value={current.jd}
                      rows={5}
                      maxLength={18000}
                      onChange={(e) => patch('jd', e.currentTarget.value)}
                    />
                  </Field>
                  <Field label="本行公告链接" help="留空沿用上方公告网页。不同网页请分批导入。">
                    <input
                      type="url"
                      maxLength={2500}
                      value={current.source}
                      placeholder={url || '沿用公告网页'}
                      onChange={(e) => patch('source', e.currentTarget.value)}
                    />
                  </Field>
                  {current.source && publicPage(current.source) && publicPage(current.source) !== page && (
                    <Button
                      small
                      kind="text"
                      onClick={() => {
                        originalChanged()
                        setUrl(current.source)
                        setRows(rows.map((r) => blank(r.data)))
                      }}
                    >
                      以本行链接另选一批
                    </Button>
                  )}
                  <small>只写日期按当天 23:59:59 记录。未注明截止时间可留空。</small>
                </div>
              </div>
              <div className="nt-confirm">
                <div>
                  <CheckBox
                    checked={confirmed}
                    disabled={!!block}
                    onChange={(e) => setConfirmed(e.currentTarget.checked)}
                  >
                    我已核对所选 {selected.length} 个岗位的原文、企业、截止日期和官方链接
                  </CheckBox>
                  <small className={block ? 'nt-warn' : ''}>
                    {block || '每次最多 100 个，仅保存至本机搜索库，不投递、不联系企业。'}
                  </small>
                </div>
                <Button icon={Check} kind="primary" disabled={!confirmed || !!block} onClick={capture}>
                  导入所选 ({selected.length})
                </Button>
              </div>
            </>
          )}
        </div>
      </fieldset>
    </section>
  )
}
