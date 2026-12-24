import { useEffect, useRef, useState } from 'react'
import { Check, Copy, FileSearch, ShieldCheck } from 'lucide-react'
import { rpc } from '../data'
import { Button, CheckBox, Field, Notice } from '../shared'
import './BrowserImport.css'

const platforms = [
  ['zhipin.com', 'boss', 'BOSS 直聘'],
  ['zhaopin.com', 'zhaopin', '智联招聘'],
  ['51job.com', '51job', '前程无忧'],
  ['liepin.com', 'liepin', '猎聘'],
  ['lagou.com', 'lagou', '拉勾'],
  ['nowcoder.com', 'nowcoder', '牛客'],
  ['shixiseng.com', 'shixiseng', '实习僧'],
]
const reasons: Record<string, string> = {
  'login-required': '页面要求登录，读取已停止。',
  'verification-required': '页面要求安全验证，读取已停止。',
  'user-stop': '已取消本次读取。',
  blocked: '网页限制访问，读取已停止。',
  'layout-changed': '未识别到可见的完整岗位卡片，请核对网页结构或改用其他入口。',
  unsupported: '页面与授权不一致或不支持此页面。',
  timeout: '读取超时，请重新授权。',
}
type Ticket = {
  requestId: string
  url: string
  extensionId: string
  page: number
  limit: number
  expiresAt: number
}
type Item = {
  company: string
  title: string
  source: string
  jd: string
  city?: string
  pay?: string
  notes?: string
}
type Preview = {
  name: string
  url: string
  preview: {
    v: number
    requestId: string
    op: string
    reason?: string
    items?: Item[]
    more?: boolean
    authoritative?: boolean
  }
}
type Counts = { added: number; changed: number; unchanged: number }

function pageInfo(input: string) {
  let u: URL
  try {
    u = new URL(input.trim())
  } catch {
    return null
  }
  if (
    u.protocol !== 'https:' ||
    u.username ||
    u.password ||
    u.port ||
    u.hash ||
    !u.hostname.includes('.') ||
    !/^[a-z0-9.-]+$/i.test(u.hostname) ||
    /(?:^|\.)[0-9]+$|(?:^|\.)(localhost|local|internal)$/i.test(u.hostname) ||
    !/^[/a-z0-9_.~-]+$/i.test(u.pathname)
  )
    return null
  const target = platforms.find(([domain]) => u.hostname === domain || u.hostname.endsWith('.' + domain))
  const clean = new URL(u.origin + u.pathname)
  let query = '',
    city = '',
    page = 0
  for (const [key, value] of u.searchParams) {
    if (
      /^(id|jobid|job_id|jobnumber|jobno|positionid|position_id|postid|jobadid|positioncode|recruitid|jobcode)$/i.test(
        key,
      ) &&
      /^[\w-]{1,96}$/.test(value)
    ) {
      clean.searchParams.append(key, value)
    } else if (
      /^(query|keyword|keywords|kw|k|city|cityid|citycode|workcity|page|p|pageno|pagenum|pagesize)$/i.test(
        key,
      ) &&
      /^[\p{L}\p{N} +#._,-]{0,120}$/u.test(value)
    ) {
      clean.searchParams.append(key, value)
      if (/^(query|keyword|keywords|kw|k)$/i.test(key)) query = value.trim()
      if (/^(city|cityid|citycode|workcity)$/i.test(key)) city = value.trim().slice(0, 60)
      if (/^(page|p|pageno|pagenum)$/i.test(key) && /^\d+$/.test(value)) page = Number(value)
    }
  }
  return {
    url: clean.href,
    name: target?.[2] || u.hostname,
    extensionId: 'jobdesk.source.' + (target?.[1] || 'enterprise'),
    query: query || '当前页可见岗位',
    city,
    page,
  }
}

const numberOK = (n: number, max: number) => Number.isInteger(n) && n > 0 && n <= max
const errorText = (error: unknown) =>
  typeof error === 'string' ? error : '操作未完成，请核对当前工作台状态。'

export function BrowserImport({ refresh }: { refresh: () => void }) {
  const [address, setAddress] = useState('')
  const [page, setPage] = useState(1)
  const [limit, setLimit] = useState(30)
  const [consent, setConsent] = useState(false)
  const [ticket, setTicket] = useState<Ticket>()
  const [seconds, setSeconds] = useState(0)
  const [reply, setReply] = useState('')
  const [checked, setChecked] = useState<Preview>()
  const [selected, setSelected] = useState<Set<number>>(new Set())
  const [error, setError] = useState('')
  const [status, setStatus] = useState('')
  const [busy, setBusy] = useState(false)
  const active = useRef(false)
  const info = pageInfo(address)
  const currentPage = info?.page || page
  const items = checked?.preview.items || []
  const canBegin = !!info && consent && numberOK(currentPage, 1000) && numberOK(limit, 100)
  const step = checked ? 3 : ticket ? 2 : 1

  useEffect(
    () => () => {
      if (active.current) void rpc('observation_cancel').catch(() => {})
    },
    [],
  )
  useEffect(() => {
    if (!ticket) return
    const tick = () => setSeconds(Math.max(0, Math.ceil((ticket.expiresAt - Date.now()) / 1000)))
    tick()
    const timer = window.setInterval(tick, 1000)
    return () => window.clearInterval(timer)
  }, [ticket])

  function clear() {
    active.current = false
    setTicket(undefined)
    setChecked(undefined)
    setSelected(new Set())
    setReply('')
    setConsent(false)
  }
  async function run(work: () => Promise<void>) {
    if (busy) return
    setBusy(true)
    setError('')
    setStatus('')
    try {
      await work()
    } catch (e) {
      setError(errorText(e))
    } finally {
      setBusy(false)
    }
  }
  function begin() {
    if (!info || !canBegin) return
    void run(async () => {
      const scope = {
        extensionId: info.extensionId,
        url: info.url,
        query: info.query,
        city: info.city,
        page: currentPage,
        limit,
      }
      active.current = true
      const issued = await rpc<Ticket>('observation_begin', { consent, scope })
      setSeconds(Math.max(0, Math.ceil((issued.expiresAt - Date.now()) / 1000)))
      setTicket(issued)
    })
  }
  function cancel() {
    void run(async () => {
      try {
        await rpc('observation_cancel')
      } finally {
        clear()
      }
    })
  }
  function preview() {
    if (!ticket || !seconds || !reply.trim()) return
    void run(async () => {
      if (new TextEncoder().encode(reply).length > 4 * 1024 * 1024) throw '回执超过 4 MB，请减少岗位条数。'
      let parsed: unknown
      try {
        parsed = JSON.parse(reply)
      } catch {
        throw '回执不是完整的 JSON，请重新复制。'
      }
      let data: Preview
      try {
        data = await rpc<Preview>('observation_preview', { reply: parsed })
      } finally {
        clear()
      }
      const observed = data.preview
      if (observed.v !== 2 || data.url !== ticket.url || observed.requestId !== ticket.requestId)
        throw '回执与当前授权不符。'
      if (observed.op === 'jobs.stopped') throw reasons[observed.reason || ''] || '本次读取已停止。'
      if (
        observed.op !== 'jobs.observed' ||
        observed.authoritative !== false ||
        !observed.items?.length ||
        observed.items.length > ticket.limit
      )
        throw '此回执没有可核对的局部岗位。'
      active.current = true
      setChecked(data)
    })
  }
  function save() {
    if (!checked || !selected.size) return
    void run(async () => {
      const counts = await rpc<Counts>('search_capture', {
        kind: 'browser',
        name: checked.name,
        url: checked.url,
        items: items.filter((_, i) => selected.has(i)),
      })
      clear()
      setStatus(
        '已入搜索库 · 新增 ' + counts.added + ' · 变化 ' + counts.changed + ' · 未变 ' + counts.unchanged,
      )
      refresh()
    })
  }
  return (
    <section className="card sc-panel browser-import" aria-label="浏览器岗位采集">
      <header>
        <strong>浏览器当前页</strong>
        <ol>
          {['授权', '校验回执', '勾选入库'].map((name, i) => (
            <li key={name} aria-current={step === i + 1 ? 'step' : undefined}>
              {i + 1}　{name}
            </li>
          ))}
        </ol>
      </header>
      {error && (
        <div role="alert">
          <Notice variant="warn">{error}</Notice>
        </div>
      )}
      {status && (
        <div role="status">
          <Notice>{status}</Notice>
        </div>
      )}
      {step === 1 && (
        <>
          <p>
            先在 Chrome 或 Edge 打开岗位列表，完成筛选后粘贴当前页网址。只读取当前可见卡片，不翻页、不投递。
          </p>
          <details>
            <summary>首次使用 · 加载浏览器扩展</summary>
            <p>
              在浏览器扩展管理页开启开发者模式，选择“加载已解压的扩展程序”，选中项目或发布包里的{' '}
              <code>extensions/browser</code> 文件夹。将“求职工作台 · 当前页岗位”固定到工具栏。
            </p>
            <p>
              支持尝试读取 BOSS
              直聘、智联招聘、前程无忧、猎聘、拉勾、牛客、实习僧及企业招聘官网。遇到登录、验证或访问受限会停止。
            </p>
          </details>
          <div className="bi-fields">
            <Field label="公开岗位列表网址">
              <input
                type="url"
                autoComplete="off"
                disabled={busy}
                value={address}
                placeholder="https://…"
                onChange={(e) => {
                  setAddress(e.target.value)
                  setConsent(false)
                  setPage(1)
                }}
                onPaste={(e) => {
                  const clean = pageInfo(e.clipboardData.getData('text'))
                  if (clean) {
                    e.preventDefault()
                    setAddress(clean.url)
                    setConsent(false)
                    setPage(1)
                  }
                }}
              />
            </Field>
            <Field label="当前页码">
              <input
                type="number"
                value={currentPage || ''}
                disabled={busy || !!info?.page}
                min={1}
                max={1000}
                onChange={(e) => {
                  setPage(Number(e.target.value))
                  setConsent(false)
                }}
              />
            </Field>
            <Field label="条数上限">
              <input
                type="number"
                value={limit || ''}
                disabled={busy}
                min={1}
                max={100}
                onChange={(e) => {
                  setLimit(Number(e.target.value))
                  setConsent(false)
                }}
              />
            </Field>
          </div>
          {info ? (
            <div className="bi-scope">
              <strong>{info.name}</strong> · {info.query}
              {info.city && ' · ' + info.city}
              <small>{info.url}</small>
            </div>
          ) : (
            <small>请使用公开 HTTPS 网址，不含 # 路由。仅保留公开路径、职位编号和常用搜索条件。</small>
          )}
          <CheckBox disabled={busy || !info} checked={consent} onChange={(e) => setConsent(e.target.checked)}>
            已核对网址和页码，授权只读本页可见岗位，最多 {limit || 0} 条
          </CheckBox>
          <div className="bi-actions">
            <Button kind="primary" icon={ShieldCheck} disabled={busy || !canBegin} onClick={begin}>
              生成一次性授权
            </Button>
            <small>120 秒有效 · 核对后才可入搜索库</small>
          </div>
        </>
      )}
      {ticket && (
        <>
          <div className="bi-scope">
            <strong>{seconds ? '剩余 ' + seconds + ' 秒' : '授权已过期，请重新生成'}</strong>
            <small>{ticket.url}</small>
          </div>
          <p>复制授权，在该浏览器标签页打开扩展，粘贴后确认读取。将扩展生成的回执复制回来。</p>
          <div className="bi-copy">
            <textarea
              rows={2}
              readOnly
              aria-label="一次性授权"
              value={JSON.stringify(ticket)}
              onFocus={(e) => e.target.select()}
            />
            <Button
              icon={Copy}
              disabled={busy || !seconds}
              onClick={() =>
                void run(async () => {
                  try {
                    await navigator.clipboard.writeText(JSON.stringify(ticket))
                    setStatus('已复制授权，请在扩展中粘贴。')
                  } catch {
                    throw '请选中授权文本，按 Ctrl+C 复制。'
                  }
                })
              }
            >
              复制授权
            </Button>
          </div>
          <Field label="浏览器回执">
            <textarea
              rows={4}
              value={reply}
              maxLength={4194304}
              disabled={busy || !seconds}
              spellCheck={false}
              onChange={(e) => setReply(e.target.value)}
              placeholder="在此粘贴扩展生成的完整回执"
            />
          </Field>
          <div className="bi-actions">
            <Button
              kind="primary"
              icon={FileSearch}
              onClick={preview}
              disabled={busy || !seconds || !reply.trim()}
            >
              校验并预览
            </Button>
            <Button onClick={cancel} disabled={busy}>
              {seconds ? '撤销授权' : '重新授权'}
            </Button>
            <small>送交本机校验后，授权即失效。</small>
          </div>
        </>
      )}
      {checked && (
        <>
          <div className="bi-scope">
            <strong>
              {checked.name} · {items.length} 条局部观察
            </strong>
            <small>{checked.url}</small>
          </div>
          <p>
            请展开核对岗位和来源。卡片可能缺少要求，未显示的岗位不会标记下架。
            {checked.preview.more && '本页之外可能还有岗位。'}
          </p>
          <div className="bi-actions">
            <CheckBox
              checked={selected.size === items.length}
              disabled={busy}
              onChange={(e) => setSelected(new Set(e.target.checked ? items.map((_, i) => i) : []))}
            >
              全选本批
            </CheckBox>
            <small>
              已选 {selected.size} / {items.length}
            </small>
          </div>
          <div className="bi-results">
            {items.map((item, i) => (
              <div className="bi-row" key={i}>
                <input
                  type="checkbox"
                  disabled={busy}
                  checked={selected.has(i)}
                  aria-label={'选择 ' + item.company + ' ' + item.title}
                  onChange={(e) => {
                    const next = new Set(selected)
                    if (e.target.checked) next.add(i)
                    else next.delete(i)
                    setSelected(next)
                  }}
                />
                <details>
                  <summary>
                    <strong>{item.title}</strong>　
                    {[item.company, item.city, item.pay].filter(Boolean).join(' · ')}
                  </summary>
                  <p>{item.jd}</p>
                  <small>{item.notes}</small>
                  <small>{item.source}</small>
                </details>
              </div>
            ))}
          </div>
          <div className="bi-actions">
            <Button kind="primary" icon={Check} disabled={busy || !selected.size} onClick={save}>
              确认入搜索库 · {selected.size}
            </Button>
            <Button onClick={cancel} disabled={busy}>
              放弃预览
            </Button>
            <small>不改正式岗位库</small>
          </div>
        </>
      )}
    </section>
  )
}
