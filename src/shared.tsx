import {
  createContext,
  useContext,
  useEffect,
  useRef,
  useState,
  type ReactNode,
  type ButtonHTMLAttributes,
  type InputHTMLAttributes,
} from 'react'
import {
  ArrowLeft,
  Check,
  ChevronRight,
  FileText,
  Inbox,
  Search,
  X,
  LoaderCircle,
  type LucideIcon,
} from 'lucide-react'
import {
  type AppState,
  type Doc,
  type Job,
  type Page,
  employer,
  money,
  status,
  tone,
  bytes,
  filed,
  goJob,
  tabs,
} from './data'

export const DeskContext = createContext<AppState | null>(null)
export const useDesk = () => useContext(DeskContext)!
export function Button({
  icon: Icon,
  kind = '',
  children,
  className = '',
  small,
  ...attrs
}: ButtonHTMLAttributes<HTMLButtonElement> & {
  kind?: string
  icon?: LucideIcon
  small?: boolean
}) {
  return (
    <button
      type="button"
      className={['button', kind, small ? 'small' : '', className].join(' ')}
      {...attrs}
    >
      {Icon && <Icon size={small ? 14 : 16} aria-hidden />}
      {children}
    </button>
  )
}
export function IconButton({
  icon: Icon,
  title,
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & {
  icon: LucideIcon
  title: string
}) {
  return (
    <button type="button" aria-label={title} title={title} className="icon-btn" {...rest}>
      <Icon size={17} />
    </button>
  )
}
export function Badge({
  children,
  color,
  dot = true,
}: {
  children: ReactNode
  color?: string
  dot?: boolean
}) {
  return (
    <span className={'badge ' + (color || tone(String(children)))}>
      {dot && <i />}
      {children}
    </span>
  )
}
export function Company({ name, large = false }: { name: string; large?: boolean }) {
  const n = employer(name)
  const color = Array.from(n).reduce((acc, c) => acc + c.charCodeAt(0), 0) % 6
  const short = /^[a-z]/i.test(n)
    ? n.slice(0, 2).toUpperCase()
    : n.includes('七化建')
      ? '七'
      : n.slice(0, 1)
  return (
    <span className={'company c' + color + (large ? ' large' : '')} aria-hidden>
      {short}
    </span>
  )
}
export function Kind({ file }: { file: Doc }) {
  return <div className={'filetype ' + file.kind}>{file.kind === 'docx' ? 'W' : 'PDF'}</div>
}
export function FileLine({ file, sub, extra }: { file?: Doc; sub?: ReactNode; extra?: ReactNode }) {
  if (!file) return <p className="muted">还没有选择简历</p>
  return (
    <div className="file-line">
      <Kind file={file} />
      <div className="grow">
        <strong className="wrap">{file.name}</strong>
        <small>
          {sub || file.label} · {bytes(file.size)}
        </small>
      </div>
      {extra}
    </div>
  )
}
export function Empty({
  title,
  desc,
  children,
  icon: Icon = Inbox,
}: {
  title: string
  desc?: string
  children?: ReactNode
  icon?: LucideIcon
}) {
  return (
    <div className="empty">
      <Icon size={27} />
      <strong>{title}</strong>
      {desc && <p>{desc}</p>}
      {children}
    </div>
  )
}
export function Heading({
  title,
  sub,
  children,
}: {
  title: string
  sub?: ReactNode
  children?: ReactNode
}) {
  return (
    <div className="page-header">
      <div>
        <h1>{title}</h1>
        {sub && <p className="muted">{sub}</p>}
      </div>
      {children && <div className="row actions">{children}</div>}
    </div>
  )
}
export function Section({
  title,
  num,
  children,
  className = '',
}: {
  title: ReactNode
  num?: number
  children?: ReactNode
  className?: string
}) {
  return (
    <div className={'section ' + className}>
      <h2>
        {title}
        {num !== undefined && <em className="count">{num}</em>}
      </h2>
      {children}
    </div>
  )
}
export function Crumb({ label }: { label?: string }) {
  const a = useDesk()
  return (
    <div className="crumb">
      <button onClick={a.back}>
        <ArrowLeft size={15} />
        {tabs[a.page.tab]}
      </button>
      <ChevronRight size={14} />
      {label || '岗位简介'}
    </div>
  )
}
export function Field({
  children,
  label,
  help,
  wide = false,
}: {
  children: ReactNode
  label: string
  help?: ReactNode
  wide?: boolean
}) {
  return (
    <label className={'field' + (wide ? ' wide' : '')}>
      <span>{label}</span>
      {children}
      {help && <small>{help}</small>}
    </label>
  )
}
export function CheckBox({ children, ...rest }: InputHTMLAttributes<HTMLInputElement>) {
  return (
    <label className="checkbox">
      <input type="checkbox" {...rest} />
      <span>{children}</span>
    </label>
  )
}
export function Notice({ children, variant = 'info' }: { children: ReactNode; variant?: string }) {
  return <div className={'notice ' + variant}>{children}</div>
}
export function SearchBox({
  value,
  onChange,
  hint = '搜索公司、职位或城市',
}: {
  value: string
  onChange: (s: string) => void
  hint?: string
}) {
  return (
    <div className="search">
      <Search size={16} />
      <input
        type="search"
        aria-label={hint}
        placeholder={hint}
        value={value}
        onChange={(e) => onChange(e.currentTarget.value)}
      />
    </div>
  )
}
export function Pills({
  items,
  value,
  change,
  label = '分类',
}: {
  items: [string, string, number?][]
  value: string
  change: (key: string) => void
  label?: string
}) {
  return (
    <div role="group" aria-label={label} className="pills">
      {items.map(([k, t, n]) => (
        <button type="button" key={k} aria-pressed={value === k} onClick={() => change(k)}>
          {t}
          {n != null && <span>{n}</span>}
        </button>
      ))}
    </div>
  )
}
export function More({
  children,
  page,
  click,
}: {
  children: ReactNode
  page?: Page
  click?: () => void
}) {
  const a = useDesk()
  return (
    <button type="button" className="more" onClick={() => (click ? click() : page && a.go(page))}>
      {children}
      <ChevronRight size={14} />
    </button>
  )
}
export function JobsTable({
  rows,
  compact = false,
  applied = false,
  select,
  marked,
}: {
  rows: Job[]
  compact?: boolean
  applied?: boolean
  select?: (j: Job) => void
  marked?: Set<string>
}) {
  const a = useDesk()
  const [limit, setLimit] = useState(45)
  if (!rows.length) return <Empty title="没有符合条件的岗位" desc="换个关键词或调整筛选条件。" />
  return (
    <div className={'job-table' + (compact ? ' compact' : '') + (applied ? ' applied' : '')}>
      <div className="table-line table-head">
        <span>公司</span>
        <span>岗位</span>
        <span className="city">城市</span>
        <span className="pay">{applied ? '投递日期' : '固定月薪'}</span>
        <span>进度</span>
        <span />
      </div>
      {rows.slice(0, limit).map((j) => (
        <div className={'wide-job-row' + (compact || select ? '' : ' with-feedback')} key={j.id}>
          <button
            type="button"
            key={j.id}
            className="table-line record"
            onClick={() => (select ? select(j) : goJob(a, j))}
          >
            <div className="company-cell">
              <Company name={j.company} />
              <strong className="ellipsis" title={j.company}>
                {employer(j.company)}
              </strong>
            </div>
            <div className="job-cell">
              <div title={j.title} className="ellipsis">
                {j.title}
              </div>
              {!compact && (
                <small className="ellipsis">
                  {j.direction || '未分类'} · {j.batch || j.source_kind || j.origin}
                </small>
              )}
            </div>
            <span title={j.city} className="city ellipsis">
              {j.city || '待核实'}
            </span>
            <span
              title={applied ? filed(j) : j.pay}
              className={'pay ' + (!applied && j.salary ? 'numeric' : '')}
            >
              {applied ? (j.confirmed ? filed(j).slice(0, 10) : '待核实') : money(j.salary)}
            </span>
            <span>
              <Badge>{status(j)}</Badge>
            </span>
            {marked?.has(j.sig) ? (
              <Check size={16} className="accent" />
            ) : (
              <ChevronRight className="end" size={15} />
            )}
          </button>
          {!compact && !select && <QuickFeedback job={j} />}
        </div>
      ))}
      {rows.length > limit && (
        <Button kind="text" onClick={() => setLimit((v) => v + 45)}>
          继续显示剩余 {rows.length - limit} 个岗位
        </Button>
      )}
    </div>
  )
}
export function Spinner({ text = '正在读取本机资料' }: { text?: string }) {
  return (
    <div className="loading">
      <LoaderCircle size={18} className="spin" />
      {text}
    </div>
  )
}
export function Modal({
  title,
  sub,
  wide,
  children,
  footer,
  close,
}: {
  title: string
  sub?: string
  wide?: boolean
  children: ReactNode
  footer?: ReactNode
  close?: () => void
}) {
  const d = useDesk()
  const ref = useRef<HTMLDialogElement>(null)
  const dismiss = () => {
    if (!d.busy) {
      if (close) close()
      else d.open(null)
    }
  }
  useEffect(() => {
    const el = ref.current!
    el.showModal()
    const prev = document.body.style.overflow
    document.body.style.overflow = 'hidden'
    return () => {
      el.close()
      document.body.style.overflow = prev
    }
  }, [])
  return (
    <dialog
      ref={ref}
      className={'modal' + (wide ? ' broad' : '')}
      aria-labelledby="modal-title"
      onCancel={(e) => {
        e.preventDefault()
        dismiss()
      }}
    >
      <div className="modal-header">
        <div>
          <h2 id="modal-title">{title}</h2>
          {sub && <p>{sub}</p>}
        </div>
        <IconButton title="关闭" disabled={!!d.busy} icon={X} onClick={dismiss} />
      </div>
      <div className="modal-body">{children}</div>
      {footer && (
        <div className="modal-footer">
          {d.busy && <LoaderCircle aria-label="处理中" className="spin" size={16} />}
          {footer}
        </div>
      )}
    </dialog>
  )
}
export function PopToast({
  message,
  error,
  clear,
}: {
  message: string
  error: boolean
  clear: () => void
}) {
  const inner = (
    <>
      <span>{message}</span>
      <IconButton title="关闭提示" icon={X} onClick={clear} />
    </>
  )
  const p = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const node = p.current
    if (node && 'showPopover' in node && !node.matches(':popover-open')) node.showPopover()
    return () => {
      if (node?.matches(':popover-open')) node.hidePopover()
    }
  }, [message])
  return (
    <div
      ref={p}
      popover="manual"
      role={error ? 'alert' : 'status'}
      className={'toast' + (error ? ' error' : '')}
    >
      {inner}
    </div>
  )
}
export const SimpleDocIcon = FileText
import { QuickFeedback } from './learning'
