import {
  useState,
  useEffect,
  useRef,
  useCallback,
  Component,
  type ComponentType,
  type ReactNode,
} from 'react'
import { createRoot } from 'react-dom/client'
import {
  PanelsTopLeft,
  Search,
  GraduationCap,
  Mail,
  BriefcaseBusiness,
  FileCheck2,
  ClipboardList,
  CalendarClock,
  Files,
  SlidersHorizontal,
  ShieldCheck,
  Workflow,
  LockKeyhole,
  ChevronsDown,
  RotateCw,
  type LucideIcon,
} from 'lucide-react'
import {
  rpc,
  type Desk,
  type Snapshot,
  type Call,
  type Dialog,
  type Page,
  type Tab,
  type Result,
  tabs,
  isQueue,
} from './data'
import { Button, DeskContext, Empty, Field, IconButton, Spinner, PopToast } from './shared'
import { Today, Jobs, Inbox, Library } from './lists'
import { Details } from './role'
import { TrackingCenter, TrackingSession } from './tracking'
import { FeedSession } from './feed-clock'
import { Operations, Preferences, Security } from './settings'
import { Dialogs } from './dialogs'
import { TaskStrip, useTask } from './tasks'
import brand from '../src-tauri/icons/icon.svg'
import './style.css'
import { SearchWorkspace } from './workbench/SearchWorkspace'
import { PageBoundary } from './workbench/pages'
import { LabPage } from './lab'
import './wide.css'

const pages: Record<Tab, ComponentType> = {
  today: Today,
  search: SearchWorkspace,
  inbox: Inbox,
  jobs: Jobs,
  review: Jobs,
  applications: Jobs,
  tracking: TrackingCenter,
  docs: Library,
  manager: Operations,
  lab: LabPage,
  settings: Preferences,
  security: Security,
}

const nav: [Tab, LucideIcon][][] = [
  [
    ['today', PanelsTopLeft],
    ['inbox', Mail],
  ],
  [
    ['search', Search],
    ['jobs', BriefcaseBusiness],
    ['review', FileCheck2],
    ['applications', ClipboardList],
    ['tracking', CalendarClock],
    ['docs', Files],
  ],
  [
    ['manager', Workflow],
    ['lab', GraduationCap],
    ['settings', SlidersHorizontal],
    ['security', ShieldCheck],
  ],
]
const operations: Record<string, string> = {
  run: '正在筛选岗位并整理文档',
  test_model: '正在测试模型连接',
  ask: '正在等待模型回复',
  sync_mail: '正在检查招聘邮件',
  restore: '正在恢复并验证资料',
  backup: '正在生成加密备份',
  dispatch: '正在核实渠道与提交状态',
  verify: '正在校验附件',
}
const messageOf = (e: unknown) => (typeof e === 'string' ? e : '操作未完成，请检查本地连接后重试。')
function Gate({ unlock, busy }: { unlock: Call; busy: boolean }) {
  const [pin, set] = useState('')
  return (
    <main className="center">
      <form
        className="gate card stack"
        onSubmit={async (e) => {
          e.preventDefault()
          if (!busy) {
            await unlock('unlock', { pin })
            set('')
          }
        }}
      >
        <img src={brand} width="43" alt="" />
        <h1>求职工作台已锁定</h1>
        <Field label="工作台口令">
          <input
            autoFocus
            type="password"
            autoComplete="off"
            value={pin}
            onChange={(e) => set(e.currentTarget.value)}
          />
        </Field>
        <Button icon={LockKeyhole} type="submit" kind="primary" disabled={!pin || busy}>
          解锁
        </Button>
      </form>
    </main>
  )
}
function Desktop() {
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null)
  const [failure, setFailure] = useState('')
  const [busy, setBusy] = useState('')
  const [page, setPage] = useState<Page>({ tab: 'today' })
  const [dialog, setDialog] = useState<Dialog | null>(null)
  const [notice, setNotice] = useState<{
    message: string
    error: boolean
  } | null>(null)
  const [reviewed, setMarked] = useState<Set<string>>(new Set())
  const [revision, bump] = useState(0)
  const main = useRef<HTMLElement>(null)
  const memory = useRef<{ p: Page; scroll: number }[]>([])
  const mutex = useRef(false)
  const readSequence = useRef(0)
  const toast = useCallback((message: string, error = false) => setNotice({ message, error }), [])
  useEffect(() => {
    if (!notice) return
    const timeout = setTimeout(() => setNotice(null), notice.error ? 8000 : 4800)
    return () => clearTimeout(timeout)
  }, [notice])
  const reload = useCallback(async () => {
    const sequence = ++readSequence.current
    const current = await rpc<Snapshot>('state')
    if (sequence !== readSequence.current) return
    if (current.locked) {
      setPage({ tab: 'today' })
      setDialog(null)
      memory.current = []
      setMarked(new Set())
    } else
      setMarked(
        (old) =>
          new Set(
            [...old].filter((sig) =>
              current.jobs.some((j) => isQueue(j) && !j.blockers.length && j.sig === sig),
            ),
          ),
      )
    setSnapshot(current)
    setFailure('')
  }, [])
  const { task, stopTask, clearTask, watch, checking } = useTask(reload, toast)
  // Other applications can contribute while this window stays open. Skip refresh
  // during a modal or local action, and never replay that action from the timer.
  useEffect(() => {
    if (!snapshot || snapshot.locked || busy || dialog || !snapshot.mcp?.available) return
    let alive = true,
      checking = false
    const timer = setInterval(async () => {
      if (checking || mutex.current) return
      checking = true
      try {
        const next = await rpc<{
          epoch: number
          revision: number
          pending: number
        }>('mcp_status')
        if (!alive || mutex.current) return
        if (next.epoch !== snapshot.mcp.epoch || next.revision !== snapshot.revision) {
          if (next.pending > snapshot.mcp.clients.filter((c) => c.access === 'pending').length)
            toast('有新的 MCP 连接申请，请到托管中心核对。')
          await reload()
        }
      } catch {
        /* a subsequent tick can recover */
      } finally {
        checking = false
      }
    }, 2200)
    return () => {
      alive = false
      clearInterval(timer)
    }
  }, [snapshot, busy, dialog, reload, toast])
  useEffect(() => {
    if (snapshot?.locked) clearTask()
    else if (snapshot?.task) watch(snapshot.task)
  }, [snapshot, watch, clearTask])
  useEffect(() => {
    reload().catch((e) => setFailure(messageOf(e)))
  }, [reload])
  const back = useCallback(() => {
    if (mutex.current) return
    const h = memory.current.pop()
    setPage(h?.p || { tab: 'today' })
    setDialog(null)
    requestAnimationFrame(() => main.current?.scrollTo(0, h?.scroll || 0))
  }, [])
  const go = useCallback(
    (p: Page, replace = false) => {
      if (mutex.current) return
      if (!replace) {
        memory.current = [
          ...memory.current.slice(-29),
          { p: page, scroll: main.current?.scrollTop || 0 },
        ]
      }
      if (!replace || p.searchView !== page.searchView) main.current?.scrollTo(0, 0)
      setPage(p)
      setDialog(null)
    },
    [page],
  )
  useEffect(() => {
    const handle = (e: KeyboardEvent) => {
      if (document.querySelector('dialog[open]')) return
      if (e.key === 'Escape' && !dialog && page.job && !mutex.current) {
        back()
        e.preventDefault()
      }
      if (e.key === 'ArrowLeft' && e.altKey && !dialog) {
        back()
        e.preventDefault()
      }
    }
    window.addEventListener('keydown', handle)
    return () => window.removeEventListener('keydown', handle)
  }, [dialog, page, back])
  const call: Call = useCallback(
    async (op, fields = {}, success = '') => {
      if (mutex.current) return
      mutex.current = true
      setBusy(op)
      const readOnly = [
        'source',
        'timeline',
        'tray',
        'export',
        'verify',
        'backup',
        'test_backup',
        'draft_text',
        'daily_open',
        'daily_export',
      ].includes(op)
      try {
        const result = await rpc<Result | null>(op, fields)
        if (result?.cancelled) return
        if (result?.task) {
          watch(result.task)
          return result
        }
        if (!readOnly) await reload()
        if (op === 'restore') {
          clearTask()
          setDialog(null)
          setPage({ tab: 'today' })
          memory.current = []
          bump((n) => n + 1)
        }
        if (success) toast(success)
        return result ?? {}
      } catch (e) {
        if (!readOnly) {
          try {
            await reload()
          } catch {
            setFailure('无法读取最新记录，请重新打开工作台核实状态。')
          }
        }
        toast(messageOf(e), true)
      } finally {
        mutex.current = false
        setBusy('')
      }
    },
    [reload, toast, watch, clearTask],
  )
  const popup = notice && <PopToast {...notice} clear={() => setNotice(null)} />
  if (failure)
    return (
      <main className="center">
        <Empty title="工作台暂时无法读取资料" desc={failure}>
          <Button icon={RotateCw} onClick={() => reload().catch((e) => setFailure(messageOf(e)))}>
            重试
          </Button>
        </Empty>
      </main>
    )
  if (!snapshot)
    return (
      <main className="center">
        <Spinner />
      </main>
    )
  if (snapshot.locked)
    return (
      <>
        <Gate unlock={call} busy={!!busy} />
        {popup}
      </>
    )
  const desk: Desk = snapshot
  const mark = (sig: string, on: boolean) =>
    setMarked((old) => {
      const next = new Set(old)
      if (on) next.add(sig)
      else next.delete(sig)
      return next
    })
  const counts: Partial<Record<Tab, number>> = {
    manager: desk.mcp?.clients.filter((c) => c.access === 'pending').length,
    inbox: desk.messages.filter((m) => !m.read).length,
    review: desk.jobs.filter(isQueue).length,
  }
  const CurrentPage = page.job ? Details : pages[page.tab]
  return (
    <DeskContext.Provider
      value={{
        desk,
        page,
        go,
        back,
        busy,
        open: setDialog,
        call,
        toast,
        reviewed,
        mark,
        task,
        stopTask,
        clearTask,
        checking,
      }}
    >
      <div className="shell" key={revision} inert={!!busy && !dialog}>
        <aside className="sidebar">
          <button className="brand" onClick={() => go({ tab: 'today' })}>
            <img src={brand} width={31} height={31} alt="" />
            求职工作台
          </button>
          <nav aria-label="工作台">
            {nav.map((group, i) => (
              <div className={'nav-part group' + i} key={i}>
                {i === 1 && <small>工作区</small>}
                {group.map(([key, Icon]) => (
                  <button
                    key={key}
                    type="button"
                    aria-current={page.tab === key ? 'page' : undefined}
                    onClick={() => go({ tab: key })}
                  >
                    <Icon size={17} />
                    {tabs[key]}
                    {!!counts[key] && <em className="count">{counts[key]}</em>}
                  </button>
                ))}
              </div>
            ))}
          </nav>
          <div className="sidebar-bottom">
            <button
              className="mode-link"
              title="查看当前运行模式"
              onClick={() => go({ tab: 'manager', section: 'mode' })}
            >
              <ShieldCheck size={16} />
              {desk.mode === 'review' ? '审核模式' : '手动模式'}
            </button>
            <IconButton
              icon={LockKeyhole}
              title={desk.has_pin ? '锁定工作台' : '设置工作台口令'}
              onClick={() => (desk.has_pin ? call('lock') : setDialog({ kind: 'pin' }))}
            />
            <IconButton icon={ChevronsDown} title="隐藏到系统托盘" onClick={() => call('tray')} />
          </div>
        </aside>
        <div className="work-column">
          <TaskStrip />
          <main ref={main} className="workspace">
            <div className="content">
              <FeedSession>
                <TrackingSession key={desk.mailbox} reload={reload}>
                  <PageBoundary
                    key={page.job ? 'job:' + page.job : page.tab}
                    title={page.job ? '岗位详情' : tabs[page.tab]}
                  >
                    <CurrentPage />
                  </PageBoundary>
                </TrackingSession>
              </FeedSession>
            </div>
          </main>
        </div>
      </div>
      {busy && !dialog && (
        <div className="busy-back">
          <Spinner text={operations[busy] || '正在处理'} />
        </div>
      )}
      {dialog && (
        <Dialogs key={dialog.kind + ('id' in dialog ? dialog.id || '' : '')} dialog={dialog} />
      )}
      {popup}
    </DeskContext.Provider>
  )
}
class Boundary extends Component<{ children: ReactNode }, { failed: boolean }> {
  state = { failed: false }
  static getDerivedStateFromError() {
    return { failed: true }
  }
  render() {
    return this.state.failed ? (
      <main className="center">
        <Empty title="页面加载中断" desc="请重新读取资料，已保存的记录仍在本机。">
          <Button onClick={() => location.reload()}>重新打开</Button>
        </Empty>
      </main>
    ) : (
      this.props.children
    )
  }
}
createRoot(document.getElementById('root')!).render(
  <Boundary>
    <Desktop />
  </Boundary>,
)
