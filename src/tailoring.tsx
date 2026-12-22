import { useEffect, useRef, useState } from 'react'
import { ArrowDown, ArrowUp, BookOpenText, ChevronRight, RotateCcw, Save } from 'lucide-react'
import { findDoc, isOpen, jobName, rpc, type Job } from './data'
import { Badge, Button, CheckBox, Field, IconButton, Modal, Notice, Pills, Spinner, useDesk } from './shared'
import './tailoring.css'

type Style = { name: string; font: string; size: number; accent: string; margin: number }
type Point = { topic: string; kind: string; clause: string; guide: string; evidence: string; source: string }
type Plan = {
  basis: string
  hard: string[]
  watch: string[]
  rows: Point[]
  parts: { title: string; lines: string[] }[]
  styles: Style[]
  text: string
}
type Line = { id: number; title: string; original: string; text: string; enabled: boolean }
const message = (error: unknown) => (typeof error === 'string' ? error : '未能读取本机资料，请重试。')

function material(plan: Plan): Line[] {
  return plan.parts
    .flatMap(({ title, lines }) => lines.map((text) => ({ title, original: text, text, enabled: true })))
    .map((item, id) => ({ ...item, id }))
}

function compose(rows: Line[]): string {
  const parts: string[] = []
  let prior = ''
  for (const row of rows) {
    if (!row.enabled || !row.text.trim()) continue
    if (row.title && row.title !== prior) parts.push('【' + row.title + '】')
    parts.push(row.text.trim())
    prior = row.title
  }
  return parts.join('\n')
}

function paragraphs(text: string) {
  return text
    .split('\n')
    .map((s) => s.trim().replace(/^【(.+)】$/, '$1'))
    .filter(Boolean)
}

// Count repeated lines independently without constructing a large diff matrix.
function extra(lines: string[], base: string[]) {
  const counts = new Map<string, number>()
  for (const s of base) counts.set(s, (counts.get(s) || 0) + 1)
  return lines.filter((s) => {
    const n = counts.get(s) || 0
    if (!n) return true
    counts.set(s, n - 1)
    return false
  })
}

function Changes({ job, plan, text }: { job: Job; plan: Plan; text: string }) {
  const { desk } = useDesk()
  const file = findDoc(desk, job.sent_doc || job.pending_doc || job.doc)
  const [prior, setPrior] = useState<string | null>(null)
  useEffect(() => {
    if (file?.kind !== 'docx' || file.text) return
    let ignore = false
    rpc<{ text: string }>('preview', { id: file.id })
      .then((data) => {
        if (!ignore) setPrior(data.text)
      })
      .catch(() => {
        if (!ignore) setPrior('')
      })
    return () => {
      ignore = true
    }
  }, [file?.id, file?.kind, file?.text])
  if (file?.kind === 'docx' && !file.text && prior === null) return <small>正在对照现有 Word 正文…</small>
  const original = file?.text || prior
  const before = paragraphs(original || plan.text)
  const after = paragraphs(text)
  const removed = extra(before, after)
  const added = extra(after, before)
  const base = original ? '岗位原附件' : '个人资料初稿'
  if (!removed.length && !added.length)
    return (
      <small>
        与{base}对照 · {before.join('\n') === after.join('\n') ? '段落内容一致' : '仅调整段落顺序'}
      </small>
    )
  const column = (title: string, lines: string[]) => (
    <div>
      <strong>
        {title} {lines.length} 段
      </strong>
      {lines.slice(0, 24).map((s, i) => (
        <p key={i}>{s}</p>
      ))}
      {lines.length > 24 && <small>这里仅列前 24 段，请查看完整材料。</small>}
    </div>
  )
  return (
    <details className="tail-diff">
      <summary>
        与{base}对照 · 移除 {removed.length} 段，新增 {added.length} 段
      </summary>
      <small>按正文逐段比较，编辑过的段落在两侧分别列出，图片和样式不参与比较。</small>
      <div>
        {column('原文', removed)}
        {column('新稿', added)}
      </div>
    </details>
  )
}

function Evidence({ plan, job }: { plan: Plan; job: Job }) {
  const linked = plan.rows.filter((row) => !!row.evidence).length
  return (
    <div className="stack tight">
      {plan.hard.length > 0 && (
        <Notice variant="warn">
          <b>硬性条件冲突</b>　{plan.hard.join('、')}。改稿不会解除投递限制。
        </Notice>
      )}
      <div className="tail-note">
        <b>{linked} 项有相关素材</b>
        <span>本机按关键词对照，相关经历不能单独证明符合要求。</span>
      </div>
      {plan.rows.length > 0 ? (
        <div className="tail-compare">
          {plan.rows.map((row) => (
            <article key={row.topic}>
              <div>
                <strong>{row.topic}</strong>
                <small>
                  {row.kind} · {row.clause}
                </small>
              </div>
              <div>
                <Badge color={row.evidence ? 'blue' : 'grey'} dot={false}>
                  {row.source || '未找到相关素材'}
                </Badge>
                {row.evidence && <p>{row.evidence}</p>}
                <small>{row.guide}</small>
              </div>
            </article>
          ))}
        </div>
      ) : (
        <Notice>暂未提取到可对照的要求。请核实岗位描述，也可以直接选用资料起草。</Notice>
      )}
      {!!plan.watch.length && <small>还需核实　{plan.watch.join('、')}</small>}
      {job.jd && (
        <details>
          <summary>查看完整岗位描述</summary>
          <p className="prose">{job.jd}</p>
        </details>
      )}
    </div>
  )
}

function Paper({ style, text }: { style: Style; text: string }) {
  const ink = '#' + style.accent
  return (
    <div
      className="tail-paper"
      aria-label="Word 版式预览"
      style={{
        fontFamily: 'Calibri, "' + style.font + '", sans-serif',
        paddingInline: (style.margin / 11906) * 100 + '%',
        fontSize: style.size * 0.6 + 'px',
        lineHeight: style.name === '紧凑' ? 1.55 : 1.75,
      }}
    >
      {text
        .split('\n')
        .map((s) => s.trim())
        .filter(Boolean)
        .map((line, i) => {
          const name = i === 0 && Array.from(line).length < 26
          const section = !name && /^【.*】$/.test(line) && Array.from(line).length < 35
          if (name)
            return (
              <div className="tail-name" key={i} style={{ color: ink }}>
                {line}
              </div>
            )
          if (section)
            return (
              <div className="tail-h" key={i} style={{ color: ink }}>
                {line.replace(/^[【】]+|[【】]+$/g, '')}
              </div>
            )
          return <p key={i}>{line}</p>
        })}
    </div>
  )
}

function Wizard({ job, dismiss }: { job: Job; dismiss: () => void }) {
  const a = useDesk()
  const [plan, load] = useState<Plan>()
  const [error, fail] = useState('')
  const [step, setStep] = useState('facts')
  const [rows, edit] = useState<Line[]>([])
  const [style, pick] = useState<Style>()
  const [file, selectFile] = useState('')
  const [pending, wait] = useState(false)
  const [checked, verify] = useState(false)
  const [closing, ask] = useState(false)
  const [dirty, mark] = useState(false)
  const [templateError, badTemplate] = useState('')
  const top = useRef<HTMLDivElement>(null)
  const alive = useRef(true)
  useEffect(() => {
    alive.current = true
    let stopped = false
    rpc<Plan>('tailor_analyze', { id: job.id })
      .then((data) => {
        if (stopped) return
        load(data)
        edit(material(data))
        pick(data.styles[0])
      })
      .catch((e) => {
        if (!stopped) fail(message(e))
      })
    return () => {
      stopped = true
      alive.current = false
    }
  }, [job.id])
  useEffect(() => {
    top.current?.closest('.modal-body')?.scrollTo(0, 0)
  }, [step, closing])
  const changed = () => {
    verify(false)
    mark(true)
  }
  const update = (next: Line[]) => {
    edit(next)
    changed()
  }
  const move = (i: number, d: number) => {
    if (rows[i + d]?.title !== rows[i].title) return
    const next = rows.slice()
    next.splice(i + d, 0, ...next.splice(i, 1))
    update(next)
  }
  const patch = (id: number, v: Partial<Line>) =>
    update(rows.map((row) => (row.id === id ? { ...row, ...v } : row)))
  const docs = a.desk.files.filter((f) => f.kind === 'docx').reverse()
  const readTemplate = async (id: string) => {
    if (!id || pending) return
    wait(true)
    badTemplate('')
    try {
      const values = await rpc<Style>('tailor_template', { id })
      if (!alive.current) return
      pick(values)
      selectFile(id)
      changed()
    } catch (e) {
      if (alive.current) badTemplate(message(e))
    } finally {
      if (alive.current) wait(false)
    }
  }
  const text = compose(rows)
  const length = Array.from(text).length
  const canSave = length >= 16 && length <= 12000 && !rows.some((row) => row.enabled && !row.text.trim())
  const close = () => {
    if (dirty) ask(true)
    else dismiss()
  }
  const save = async () => {
    if (!plan || !style || !checked || pending || !canSave) return
    const result = await a.call(
      'tailor_save',
      { id: job.id, basis: plan.basis, text, style, checked },
      isOpen(job) ? '简历已保存。请在审核材料页核对当前版本。' : '已另存到简历库，原始投递附件保留',
    )
    if (result?.doc) dismiss()
  }
  const footer = closing ? (
    <>
      <span>修改还未保存</span>
      <Button onClick={() => ask(false)}>继续编辑</Button>
      <Button kind="danger" onClick={dismiss}>
        放弃修改
      </Button>
    </>
  ) : !plan ? (
    <Button onClick={dismiss}>关闭窗口</Button>
  ) : (
    <>
      {step === 'paper' && (
        <CheckBox checked={checked} onChange={(e) => verify(e.target.checked)}>
          我已核对新稿中的个人事实
        </CheckBox>
      )}
      {step !== 'facts' && (
        <Button disabled={pending || !!a.busy} onClick={() => setStep(step === 'paper' ? 'select' : 'facts')}>
          上一步
        </Button>
      )}
      {step === 'paper' ? (
        <Button
          icon={Save}
          kind="primary"
          disabled={pending || !!a.busy || !checked || !canSave}
          onClick={save}
        >
          保存定制稿
        </Button>
      ) : (
        <Button
          icon={ChevronRight}
          kind="primary"
          onClick={() => setStep(step === 'facts' ? 'select' : 'paper')}
        >
          {step === 'facts' ? '选择与编辑素材' : '预览 Word 版式'}
        </Button>
      )}
    </>
  )
  return (
    <Modal wide title="按岗位定制简历" sub={jobName(job) + ' · 仅在本机处理'} close={close} footer={footer}>
      <div ref={top} className="tailor stack">
        {error ? (
          <Notice variant="warn">{error}</Notice>
        ) : !plan || !style ? (
          <Spinner />
        ) : (
          <>
            <div className="row space wrap-row">
              <Pills
                label="定制步骤"
                value={step}
                items={[
                  ['facts', '1  要求对照'],
                  ['select', '2  编辑素材'],
                  ['paper', '3  版式预览'],
                ]}
                change={(k) => {
                  if (!pending && !a.busy) setStep(k)
                }}
              />
              <small>
                {rows.filter((r) => r.enabled).length} 段 · {length} 字
              </small>
            </div>
            {step === 'facts' && <Evidence plan={plan} job={job} />}
            {step === 'select' && (
              <div className="stack tight">
                <small>
                  从「求职偏好」里的个人资料起草，段落按岗位相关性排序。勾选保留，修改只用于这份新稿。
                </small>
                {!rows.some((r) => r.title === '') && (
                  <Notice variant="warn">
                    缺少姓名和联系方式。请先在求职偏好中补全个人资料，或通过普通编辑器添加。
                  </Notice>
                )}
                {rows.map((row, i) => {
                  const refs = plan.rows
                    .filter((r) => r.evidence === row.original && r.source === row.title)
                    .map((r) => r.topic)
                  const title = row.title || '姓名与联系方式'
                  const info = title + '第 ' + (i + 1) + ' 段'
                  return (
                    <div key={row.id} className={'tail-line' + (row.enabled ? '' : ' muted')}>
                      <div className="row space wrap-row">
                        <CheckBox
                          checked={row.enabled}
                          onChange={(e) => patch(row.id, { enabled: e.target.checked })}
                        >
                          {title}
                        </CheckBox>
                        <div className="row">
                          {refs.length > 0 && <small>{refs.join(' · ')}</small>}
                          {row.text !== row.original && (
                            <IconButton
                              title={'还原' + info}
                              icon={RotateCcw}
                              onClick={() => patch(row.id, { text: row.original })}
                            />
                          )}
                          {rows[i - 1]?.title === row.title && (
                            <IconButton title={'上移' + info} icon={ArrowUp} onClick={() => move(i, -1)} />
                          )}
                          {rows[i + 1]?.title === row.title && (
                            <IconButton title={'下移' + info} icon={ArrowDown} onClick={() => move(i, 1)} />
                          )}
                        </div>
                      </div>
                      {row.enabled ? (
                        <textarea
                          aria-label={info}
                          rows={Math.max(1, Math.min(5, Math.ceil(row.text.length / 42)))}
                          value={row.text}
                          onChange={(e) => patch(row.id, { text: e.target.value })}
                        />
                      ) : (
                        <small>{row.text}</small>
                      )}
                      {row.enabled && row.text !== row.original && <small>原文　{row.original}</small>}
                    </div>
                  )
                })}
              </div>
            )}
            {step === 'paper' && (
              <div className="stack tight">
                <div className="tail-style">
                  <div className="tail-options">
                    {plan.styles.map((p) => (
                      <button
                        key={p.name}
                        type="button"
                        disabled={pending || !!a.busy}
                        aria-pressed={!file && style.name === p.name}
                        onClick={() => {
                          pick(p)
                          selectFile('')
                          badTemplate('')
                          changed()
                        }}
                      >
                        <i style={{ background: '#' + p.accent }} />
                        {p.name}
                      </button>
                    ))}
                  </div>
                  {!!docs.length && (
                    <Field label="借用简历库里的 Word 样式">
                      <select
                        disabled={pending || !!a.busy}
                        value={file}
                        onChange={(e) => readTemplate(e.target.value)}
                      >
                        <option value="" disabled>
                          选择一份 DOCX
                        </option>
                        {docs.map((d) => (
                          <option key={d.id} value={d.id}>
                            {d.name}
                          </option>
                        ))}
                      </select>
                    </Field>
                  )}
                </div>
                {templateError && <Notice variant="warn">{templateError}</Notice>}
                <small>
                  {pending
                    ? '正在读取样式…'
                    : style.name + ' · ' + style.font + ' · ' + style.size / 2 + ' 磅。'}
                  　{file ? '参考原件的可识别字体、字号、颜色与页边距。表格、照片和原文不复制。' : ''}
                  预览仅供参考，分页以 Word 为准。
                </small>
                {!canSave && (
                  <Notice variant="warn">请返回编辑素材，勾选的段落不能留空，全文需 16 至 12,000 字。</Notice>
                )}
                {isOpen(job) ? (
                  <small>保存后选用这份简历。更换附件将使原审核失效，需重新审核后才能提交。</small>
                ) : (
                  <small>仅保存到简历库，保留原附件。</small>
                )}
                <Changes key={job.sent_doc || job.pending_doc || job.doc} job={job} plan={plan} text={text} />
                <Paper style={style} text={text} />
              </div>
            )}
          </>
        )}
      </div>
    </Modal>
  )
}

export function TailoringPanel({ job }: { job: Job }) {
  const [open, show] = useState(false)
  const a = useDesk()
  return (
    <>
      <Button kind="soft" icon={BookOpenText} disabled={!!a.busy} onClick={() => show(true)}>
        按岗位定制简历
      </Button>
      {open && (
        <div
          onKeyDown={(e) => {
            if (e.key === 'Escape' || (e.altKey && e.key === 'ArrowLeft')) e.stopPropagation()
            if (e.altKey && e.key === 'ArrowLeft') e.preventDefault()
          }}
        >
          <Wizard key={job.id} job={job} dismiss={() => show(false)} />
        </div>
      )}
    </>
  )
}
