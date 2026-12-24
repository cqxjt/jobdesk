import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import {
  ArrowRight,
  BookmarkPlus,
  ChevronLeft,
  ChevronRight,
  Copy,
  FileSearch,
  Globe2,
  History,
  Inbox,
  ListChecks,
  Pause,
  Play,
  Plus,
  RefreshCw,
  Telescope,
  Timer,
  Trash2,
} from 'lucide-react'
import { rpc, stamp, webHost, type Payload } from '../data'
import { ExtensionInventory, type SourceExtension } from './ExtensionInventory'
import {
  Badge,
  Button,
  CheckBox,
  Company,
  Empty,
  Field,
  IconButton,
  Modal,
  Notice,
  Pills,
  SearchBox,
  Section,
  Spinner,
  useDesk,
} from '../shared'
import { Companies } from './Companies'
import { Packs } from './Packs'
import { Notices } from './Notices'
import { BrowserImport } from './BrowserImport'
import { Screening, type ScreeningReport } from './Screening'
import { CoverageSummary, EmployerGroups, EvidenceList, QualityBadge, QualityDetail, QualityFilter } from './Quality'
import { byFreshness, verdict, type Coverage, type Quality } from './qualityData'
import { SearchBar, searchFilters, useSearchNav } from '../workbench/SearchNav'
import './search.css'

const states = {
  idle: '未采集',
  ready: '待采集',
  running: '采集中',
  paused: '已暂停',
  complete: '已完成',
  blocked: '受阻',
  failed: '失败',
  partial: '部分完成',
  candidate: '待核入口',
}
const selectable = (r: Result) => r.status !== 'missing' && r.importable !== false
const marks = {
  new: '新增',
  changed: '有变化',
  unchanged: '无变化',
  missing: '疑似下架',
}
const decisions: Record<string, string> = {
  potential: '可能合适',
  review: '待核条件',
  hard: '硬性限制',
  salary: '薪资线索',
  expired: '已截止',
  exited: '已退出',
  dismissed: '已忽略',
  rejected: '未通过',
}
const modes = {
  probe: ['试采首页', '仅读取第一页，样例标题见运行记录。试采不会写入搜索结果。'],
  full: ['全量采集', '从首页开始逐页读取。只更新新增或有变化的岗位，保留已有结果。'],
  resume: ['断点续查', '从上次断点继续。没有可用续页的来源从首页复查，保留已有岗位。'],
} as const
type Mode = keyof typeof modes
type State = keyof typeof states
type Source = {
  id: string
  name: string
  category: string
  tags: string
  url: string
  adapter: string
  extensionId: string | null
  extensionEnabled: boolean
  state: State
  last_success: string
  error: string
  next_at: string
  enabled: boolean
  verified: boolean
  hours: number
  page: number
  checked: number
  total: number
  failures: number
}
type Log = {
  at: string
  source: string
  state: State
  note: string
  page: number
  read: number
  added: number
  changed: number
  duplicate: number
  seconds: number
}
type Status = {
  coverage?: Coverage
  extensions?: SourceExtension[]
  running: boolean
  armed: boolean
  error: string
  sources: Source[]
  logs: Log[]
  total: number
  changed: number
  missing: number
  strategies?: Strategy[]
}
type Filters = { query: string; source: string; filter: string }
type Strategy = Filters & { id: string; name: string }
type Revision = Partial<Pick<Result, 'title' | 'jd' | 'city' | 'pay' | 'source' | 'notes'>> & {
  version: number
  at?: string
  notice?: Pick<Quality, 'evidence' | 'fields'> & { jd?: string }
  common_requirements?: string
}
type Origin = Omit<Revision, 'version'> & { source_id: string; capturedAt?: string; pageVersion?: string }
type Result = {
  id: string
  company: string
  title: string
  city: string
  jd: string
  source_id: string
  source: string
  pay: string
  notes: string
  batch: string
  source_date: string
  deadline?: string
  last_seen: string
  status: keyof typeof marks
  version: number
  importable?: boolean
  screening?: ScreeningReport
  decision?: string
  expired?: boolean
  quality?: Quality
  common_requirements?: string
  incomplete: boolean
}
type Page = { items: Result[]; total: number }
type Action = (
  op:
    | 'add'
    | 'accept'
    | 'accept_batch'
    | 'config'
    | 'arm'
    | 'start'
    | 'pause'
    | 'save_strategy'
    | 'remove_strategy'
    | 'extension_set'
    | 'extension_restore',
  body: Payload,
  notice: string,
) => Promise<boolean>
type Popup =
  | { kind: 'start' | 'config'; ids: string[]; mode?: Mode }
  | { kind: 'add' | 'arm' }
  | { kind: 'batch'; rows: Source[] }
  | { kind: 'accept'; item: Source }
const amount = (n: number) => n.toLocaleString('zh-CN')
const message = (e: unknown) => (typeof e === 'string' ? e : '未能读取搜索记录，请刷新后重试。')
const canCollect = (s: Source) => s.extensionEnabled && s.state !== 'candidate'
const resume = (s: Source) =>
  canCollect(s) && ['ready', 'paused', 'partial', 'blocked', 'failed'].includes(s.state)
const failed = (s: Source) => s.failures > 0 || s.state === 'failed' || s.state === 'blocked'
const idsOf = (rows: Source[]) => rows.map((s) => s.id)
const names = (s: Source) => [s.name, s.tags, s.category, s.url, s.adapter].join(' ').toLowerCase()
// One employer can publish campus and experienced-hire feeds on the same host.
function sourceLabel(s: Source, list: Source[]) {
  const ambiguous = list.some(
    (other) => other.id !== s.id && other.name === s.name && other.adapter === s.adapter,
  )
  return [s.name, s.adapter, ambiguous ? s.url.replace(/^https:\/\//, '') : ''].filter(Boolean).join(' · ')
}
const tone = (s: State) =>
  s === 'complete'
    ? 'cyan'
    : s === 'running'
      ? 'blue'
      : ['blocked', 'failed', 'partial'].includes(s)
        ? 'orange'
        : 'grey'
const PER_PAGE = 20
const MAX_SELECTED = 40

function PublicLink({ url }: { url: string }) {
  const { toast } = useDesk()
  return (
    <div className="sc-link">
      <small>{url}</small>
      <IconButton
        icon={Copy}
        title="复制公开链接"
        onClick={async () => {
          try {
            await navigator.clipboard.writeText(url)
            toast('已复制公开链接')
          } catch {
            toast('无法访问剪贴板，请手动复制链接。', true)
          }
        }}
      />
    </div>
  )
}

const keywordSets = [
  ['AI 应用落地', 'AI产品 AI运营 智能体 大模型 AI应用 AI实施 人工智能'],
  ['互联网与增长', '互联网 产品运营 用户增长 用户运营 平台运营 内容运营 社区运营 电商运营'],
  ['项目与交付', '项目助理 项目工程师 交付工程师 项目管理 实施顾问'],
  ['机器人与智能制造', '机器人 具身智能 智能制造 工艺工程师 质量工程师 设备工程师'],
  ['产品与运营', '产品运营 用户运营 产品助理 商业化 管培生'],
  ['专业范围较宽', '专业不限 不限专业 理工科 工科类 接受跨专业'],
] as const

type Lead = { name: string; url: string; count: number }
function EmployerLeads({ action, revision, busy }: { action: Action; revision: number; busy: boolean }) {
  const [leads, setLeads] = useState<Lead[]>()
  const [error, fail] = useState('')
  const [query, search] = useState('')
  const [lead, pick] = useState<Lead>()
  const [url, edit] = useState('')
  const [offset, jump] = useState(0)
  useEffect(() => {
    let alive = true
    rpc<{ items: Lead[] }>('search_employers').then(
      (r) => {
        if (alive) {
          setLeads(r.items)
          fail('')
        }
      },
      (e) => {
        if (alive) fail(message(e))
      },
    )
    return () => {
      alive = false
    }
  }, [revision])
  const list = (leads ?? []).filter((l) => l.name.toLowerCase().includes(query.trim().toLowerCase()))
  if (error) return <Notice variant="warn">{error}</Notice>
  if (!leads?.length) return null
  return (
    <div className="sc-employers">
      <Section title="岗位中发现的企业" num={leads.length}>
        <SearchBox
          hint="查找未登记企业"
          value={query}
          onChange={(v) => {
            search(v)
            jump(0)
          }}
        />
      </Section>
      <small>核对岗位原文，找到企业官网后再登记。招聘软件上的职位页仅供核对。</small>
      {list.slice(offset, offset + 6).map((l) => (
        <div key={l.name} className="row wrap-row">
          <Company name={l.name} />
          <b className="grow">{l.name}</b>
          <small>{l.count} 条记录</small>
          <Button
            small
            disabled={busy}
            onClick={() => {
              pick(l)
              edit('')
            }}
          >
            核对官网
          </Button>
        </div>
      ))}
      {list.length > 6 && (
        <div className="row">
          <Button small disabled={!offset} onClick={() => jump(offset - 6)}>
            上一页
          </Button>
          <small>
            {offset / 6 + 1} / {Math.ceil(list.length / 6)}
          </small>
          <Button small disabled={offset + 6 >= list.length} onClick={() => jump(offset + 6)}>
            下一页
          </Button>
        </div>
      )}
      {lead && (
        <Modal
          title={lead.name}
          sub="从公开岗位补充官网来源"
          close={() => pick(undefined)}
          footer={
            <Button
              kind="primary"
              disabled={!url.trim() || busy}
              onClick={async () => {
                if (
                  await action(
                    'add',
                    { items: [{ name: lead.name, url: url.trim(), tags: '岗位反查', category: '其他' }] },
                    '已登记来源',
                  )
                )
                  pick(undefined)
              }}
            >
              确认登记
            </Button>
          }
        >
          <div className="stack">
            <small>岗位原文链接</small>
            <PublicLink url={lead.url} />
            <label>
              核对后的企业官网或公开招聘入口
              <input value={url} placeholder="https://" onChange={(e) => edit(e.target.value)} />
            </label>
            <Notice>登记后可在来源管理中试采首页。发现其他招聘入口时仍需本人核对。</Notice>
          </div>
        </Modal>
      )}
    </div>
  )
}

function Strategies({
  rows,
  sources,
  value,
  apply,
  busy,
  action,
}: {
  rows: Strategy[]
  sources: Source[]
  value: Filters
  apply: (filters: Filters) => void
  busy: boolean
  action: Action
}) {
  const [mode, setMode] = useState<'save' | 'remove'>()
  const [name, setName] = useState('')
  const [preferred, prefer] = useState('')
  const matches = rows.filter(
    (r) =>
      (r.query ?? '') === value.query &&
      (r.source ?? '') === value.source &&
      (r.filter ?? '') === value.filter,
  )
  const chosen = matches.find((r) => r.id === preferred) ?? matches[0]
  const exists = rows.some((r) => r.name === name.trim())
  const activeSource = sources.find((s) => s.id === value.source)
  const reuse = (id: string) => {
    const row = rows.find((r) => r.id === id)
    if (row) {
      prefer(id)
      apply(row)
    }
  }
  const removing = mode === 'remove'
  const confirm = async () => {
    if (!mode || busy) return
    const ok = removing
      ? chosen && (await action('remove_strategy', { id: chosen.id }, '已移除策略，当前搜索条件保留。'))
      : await action('save_strategy', { name: name.trim(), ...value }, '检索策略已保存在本机。')
    if (ok) setMode(undefined)
  }
  return (
    <div className="sc-strategies row wrap-row">
      <small className="grow">
        空格或逗号分隔的词匹配任意一个，加号开头的词必须匹配，如「产品 运营 +上海」。
      </small>
      <select
        aria-label="常用关键词"
        value={keywordSets.find(([, q]) => q === value.query)?.[1] ?? ''}
        onChange={(e) => apply({ ...value, query: e.target.value })}
      >
        <option value="" disabled>
          常用关键词
        </option>
        {keywordSets.map(([label, query]) => (
          <option value={query} key={label}>
            {label}
          </option>
        ))}
      </select>
      {!!rows.length && (
        <>
          <select value={chosen?.id ?? ''} aria-label="已保存的策略" onChange={(e) => reuse(e.target.value)}>
            <option value="" disabled>
              已保存的策略 · {rows.length}
            </option>
            {rows.map((r) => (
              <option
                value={r.id}
                key={r.id}
                disabled={!!r.source && !sources.some((s) => s.id === r.source)}
              >
                {r.name}
              </option>
            ))}
          </select>
          {chosen && (
            <IconButton title="移除策略" icon={Trash2} disabled={busy} onClick={() => setMode('remove')} />
          )}
        </>
      )}
      <Button
        small
        kind="text"
        icon={BookmarkPlus}
        disabled={busy || !(value.query || value.source || value.filter)}
        onClick={() => {
          setName(chosen?.name ?? keywordSets.find(([, q]) => q === value.query)?.[0] ?? '')
          setMode('save')
        }}
      >
        保存策略
      </Button>
      {mode && (
        <Modal
          title={removing ? '移除策略' : '保存检索策略'}
          close={() => {
            if (!busy) setMode(undefined)
          }}
          footer={
            <>
              <Button disabled={busy} onClick={() => setMode(undefined)}>
                取消
              </Button>
              <Button
                kind="primary"
                disabled={busy || (removing ? !chosen : !name.trim() || value.query.length > 240)}
                onClick={confirm}
              >
                {removing ? '确认移除' : exists ? '覆盖同名策略' : '确认保存'}
              </Button>
            </>
          }
        >
          <div className="stack">
            {removing ? (
              <strong>{chosen?.name}</strong>
            ) : (
              <Field label="策略名称">
                <input
                  value={name}
                  placeholder="例如 海外产品运营"
                  maxLength={40}
                  onChange={(e) => setName(e.target.value)}
                />
              </Field>
            )}
            <div className="sc-conditions">
              <p>
                <b>关键词</b>
                {value.query || '不限'}
              </p>
              <p>
                <b>来源</b>
                {activeSource ? sourceLabel(activeSource, sources) : '全部来源'}
              </p>
              <p>
                <b>状态</b>
                {value.filter === 'incomplete'
                  ? '详情不全'
                  : decisions[value.filter] || marks[value.filter as keyof typeof marks] || '全部状态'}
              </p>
            </div>
            {removing ? (
              <Notice>只移除这条本地策略。已采集的岗位和当前筛选条件会保留。</Notice>
            ) : value.query.length > 240 ? (
              <Notice variant="warn">请将关键词缩短到 240 字以内。</Notice>
            ) : exists ? (
              <Notice variant="warn">同名策略已存在，确认后将用当前条件覆盖。</Notice>
            ) : (
              <small>可在采集库中重用。保存和切换策略不会启动联网采集。</small>
            )}
          </div>
        </Modal>
      )}
    </div>
  )
}

function JobHistory({ job }: { job: Result }) {
  const [open, toggle] = useState(false)
  const [versions, set] = useState<Revision[]>()
  const [origins, setOrigins] = useState<Origin[]>([])
  const [error, fail] = useState('')
  useEffect(() => {
    if (!open || versions || error) return
    let live = true
    rpc<{ items: Revision[]; sources?: Origin[] }>('search_history', { id: job.id }).then(
      (reply) => {
        if (live) {
          set(reply.items.slice(0, 10))
          setOrigins(reply.sources ?? [])
        }
      },
      (e) => {
        if (live) fail(message(e))
      },
    )
    return () => {
      live = false
    }
  }, [open, versions, error, job.id])
  return (
    <div className="sc-history">
      <Button kind="soft" small icon={History} aria-expanded={open} onClick={() => toggle(!open)}>
        {open ? '收起历史' : '历史原文'}
      </Button>
      {open && (
        <div className="sc-versions">
          {!!origins.length && (
            <>
              <strong>各来源原文 · {origins.length}</strong>
              {origins.map((src) => (
                <details key={src.source_id}>
                  <summary>{src.source ? webHost(src.source) : '来源待核'} · {src.capturedAt || '采集时间待核'}</summary>
                  <div className="stack">
                    <small>
                      {[src.title, src.city, src.pay, src.pageVersion && '原文版本 ' + src.pageVersion]
                        .filter(Boolean).join(' · ')}
                    </small>
                    {src.common_requirements && <p className="sc-prose">统一要求　{src.common_requirements}</p>}
                    {src.notice?.jd && <p className="sc-prose">公告本行　{src.notice.jd}</p>}
                    <p className="sc-prose">{src.jd || '暂缺岗位原文'}</p>
                    <EvidenceList evidence={src.notice?.evidence} fields={src.notice?.fields} source={src.source} />
                    {src.source && <PublicLink url={src.source} />}
                  </div>
                </details>
              ))}
            </>
          )}
          {error ? (
            <div role="alert">
              <small className="warning">{error}</small>
              <Button small onClick={() => fail('')}>
                重新读取
              </Button>
            </div>
          ) : !versions ? (
            <Spinner text="正在读取本地历史" />
          ) : !versions.length ? (
            <small>暂无原文版本记录。</small>
          ) : (
            <>
              <small>最近 {versions.length} 版公开记录，仅供核对。勾选仍以打开详情时的版本为准。</small>
              {versions.map((v) => (
                <details key={v.version}>
                  <summary>
                    版本 {v.version} · {v.at ? '更新于 ' + v.at : '更新时间未记录'}
                    {v.version === job.version ? ' · 当前查看' : ''}
                  </summary>
                  <div className="stack">
                    <div>
                      <strong>{v.title || '职位名称未记录'}</strong>
                      <small>
                        {v.city || '地点待核'} · {v.pay || '薪资未披露'}
                      </small>
                    </div>
                    {v.common_requirements && <p className="sc-prose">统一要求　{v.common_requirements}</p>}
                    {v.notice?.jd && <p className="sc-prose">公告本行　{v.notice.jd}</p>}
                    <p className="sc-prose">{v.jd || '暂缺职责及任职要求'}</p>
                    {v.notes && <p className="sc-prose muted">{v.notes}</p>}
                    {v.source && <PublicLink url={v.source} />}
                  </div>
                </details>
              ))}
            </>
          )}
        </div>
      )}
    </div>
  )
}

function Results({
  action,
  busy,
  data,
  sources,
  revision,
  collect,
  add,
}: {
  action: Action
  busy: boolean
  data: Status
  sources: Source[]
  revision: number
  collect: () => void
  add: () => void
}) {
  const a = useDesk()
  const query = a.page.query ?? ''
  const { source = '', filter = '', offset = 0, quality = '', history = false } = a.page.catalogFilters ?? {}
  const update = (next: NonNullable<typeof a.page.catalogFilters>, term = query) => {
    a.go(searchFilters(a.page, { query: term, catalogFilters: { source, filter, offset: 0, ...next } }), true)
  }
  const setOffset = (n: number) => update({ offset: n })
  const [page, show] = useState<Page>()
  const [error, fail] = useState('')
  const [refresh, retry] = useState(0)
  const [selected, select] = useState<Result[]>([])
  const [detail, view] = useState<Result>()
  const [confirm, review] = useState(false)
  const [loading, wait] = useState(true)
  const [sending, send] = useState(false)
  const sendingRef = useRef(false)
  useEffect(() => {
    if (source && !sources.some((s) => s.id === source)) {
      update({ source: '' })
    }
  }, [sources, source])
  const key = JSON.stringify([query, source, filter, offset])
  const lastKey = useRef('')
  useEffect(() => {
    let alive = true
    const newFilter = key !== lastKey.current
    if (newFilter) {
      wait(true)
      fail('')
    }
    const timer = setTimeout(
      async () => {
        try {
          const next = await rpc<Page>('search_results', {
            query: query.trim(),
            source,
            filter,
            offset,
          })
          if (!alive) return
          if (offset > 0 && next.total <= offset) {
            setOffset(Math.floor(Math.max(0, next.total - 1) / PER_PAGE) * PER_PAGE)
            return
          }
          lastKey.current = key
          show(next)
          fail('')
        } catch (e) {
          if (alive) fail(message(e))
        } finally {
          if (alive) wait(false)
        }
      },
      query && newFilter ? 180 : 0,
    )
    return () => {
      alive = false
      clearTimeout(timer)
    }
  }, [revision, refresh, key, query, source, filter, offset])
  const items = page?.items ?? []
  const { recent, history: previous } = byFreshness(items.filter((row) => !quality || verdict(row.quality) === quality))
  const canFold = !query && !source && !filter && !quality && previous.length > 0
  const visible = canFold && !history ? recent : [...recent, ...previous]
  const marked = new Set(selected.map((r) => r.id))
  const eligible = visible.filter(selectable)
  const all = eligible.length > 0 && eligible.every((r) => marked.has(r.id))
  const stale = selected.some((r) =>
    items.some((x) => x.id === r.id && (x.version !== r.version || !selectable(x))),
  )
  const toggle = (rows: Result[], on: boolean) => {
    const ids = new Set(rows.map((r) => r.id))
    const next = selected.filter((r) => !ids.has(r.id))
    if (on) next.push(...rows.filter(selectable))
    if (next.length > MAX_SELECTED) {
      a.toast('一次最多勾选 40 岗，请分批送入岗位库。', true)
      return
    }
    select(next)
  }
  const apply = ({ query, filter, source }: Filters) => {
    update({ source: source ?? '', filter: filter ?? '' }, query ?? '')
  }
  const reset = () => apply({ query: '', source: '', filter: '' })
  const sendJobs = async () => {
    if (sendingRef.current || !selected.length || stale) return
    sendingRef.current = true
    send(true)
    try {
      const res = (await a.call('search_import', {
        ids: selected.map((r) => r.id),
        versions: Object.fromEntries(selected.map((r) => [r.id, r.version])),
        consent: true,
      })) as { added: number; duplicate: number } | undefined
      if (res) {
        select([])
        review(false)
        a.toast('已加入岗位库 ' + res.added + ' 岗，重复 ' + res.duplicate + ' 岗。')
      } else retry((v) => v + 1)
    } finally {
      sendingRef.current = false
      send(false)
    }
  }
  const filtered = !!(query || filter || source)
  return (
    <section className="card sc-panel" aria-label="本地搜索结果">
      <div className="sc-filters">
        <SearchBox
          hint="离线搜索公司、岗位、城市或原文"
          value={query}
          onChange={(v) => {
            update({}, v)
          }}
        />
        <select
          aria-label="按来源筛选"
          value={source}
          onChange={(e) => {
            update({ source: e.target.value })
          }}
        >
          <option value="">全部来源</option>
          {sources.map((s) => (
            <option key={s.id} value={s.id}>
              {sourceLabel(s, sources)}
            </option>
          ))}
        </select>
        <select
          aria-label="按岗位状态筛选"
          value={filter}
          onChange={(e) => {
            update({ filter: e.target.value })
          }}
        >
          <option value="">全部状态</option>
          <option value="new">新增</option>
          <option value="changed">有变化</option>
          <option value="unchanged">无变化</option>
          <option value="incomplete">详情不全</option>
          <option value="missing">疑似下架</option>
          {Object.entries(decisions).map(([k, v]) => (
            <option key={k} value={k}>
              {v}
            </option>
          ))}
        </select>
        {filtered && (
          <Button kind="text" small onClick={reset}>
            重置
          </Button>
        )}
      </div>
      <Strategies
        rows={data.strategies ?? []}
        sources={sources}
        value={{ query: query.trim(), source, filter }}
        apply={apply}
        action={action}
        busy={busy}
      />
      {!loading && !error && !!items.length && (
        <>
          <QualityFilter scope="仅本页" values={items.map((row) => row.quality)} value={quality}
            change={(quality) => update({ offset, quality })} />
          {canFold && (
            <Button small kind="text" onClick={() => update({ offset, history: !history })}>
              {history ? '收起' : '展开'}本页历史记录 · {previous.length}
            </Button>
          )}
          <EmployerGroups rows={visible} open={view} />
        </>
      )}
      <div className="row wrap-row sc-tools">
        <CheckBox
          disabled={!eligible.length || loading || !!error}
          checked={all && !loading}
          onChange={(e) => toggle(visible, e.target.checked)}
        >
          {visible.length < items.length ? '全选本页可见项' : '全选本页'}
        </CheckBox>
        <small className="grow" aria-live="polite">
          {loading ? '正在查询' : error ? '查询失败' : '查询共 ' + amount(page?.total ?? 0) + ' 岗' +
            (quality ? ' · 本页显示 ' + visible.length + ' 岗，翻页重置本页分类' : '')}
        </small>
        {!!selected.length && (
          <Button small kind="text" onClick={() => select([])}>
            清空已选
          </Button>
        )}
        <Button
          small
          icon={ListChecks}
          kind={selected.length ? 'primary' : ''}
          disabled={!selected.length || sending}
          onClick={() => review(true)}
        >
          送入岗位库复核{selected.length ? ' · ' + selected.length : ''}
        </Button>
      </div>
      {stale && <Notice variant="warn">已勾选的岗位有更新。请取消后重新勾选，核对最新原文。</Notice>}
      {error ? (
        <Empty title="搜索结果未载入" desc={error}>
          <Button small onClick={() => retry((v) => v + 1)}>
            重试查询
          </Button>
        </Empty>
      ) : loading ? (
        <Spinner text="正在查询本地记录" />
      ) : !items.length ? (
        <Empty
          icon={FileSearch}
          title={filtered ? '未匹配到岗位' : '还没有本地岗位记录'}
          desc={
            filtered
              ? '试试其他关键词，或重置来源和状态。'
              : data.running
                ? '采集正在进行，已保存的岗位会陆续显示。'
                : '先选择公开来源进行全量采集，随后可随时离线搜索。'
          }
        >
          {filtered ? (
            <Button small onClick={reset}>
              清除筛选
            </Button>
          ) : (
            !data.running && (
              <Button
                small
                kind="soft"
                icon={sources.length ? Globe2 : Plus}
                onClick={sources.length ? collect : add}
              >
                {sources.length ? '选择来源采集' : '登记来源'}
              </Button>
            )
          )}
        </Empty>
      ) : (
        <>
          <div className="sc-results">
            {!visible.length && canFold ? (
              <Empty title="本页仅有历史记录" desc="可展开本页历史记录或继续翻页。" />
            ) : !visible.length && (
              <Empty title="本页暂无此类岗位" desc="可继续翻页核对其他记录。">
                <Button small onClick={() => update({ offset })}>显示本页全部</Button>
              </Empty>
            )}
            {visible.map((row) => (
              <article className={'sc-result' + (marked.has(row.id) ? ' selected' : '')} key={row.id}>
                <input
                  type="checkbox"
                  aria-label={'选择 ' + row.company + ' ' + row.title}
                  checked={marked.has(row.id)}
                  disabled={!marked.has(row.id) && (!selectable(row) || selected.length >= MAX_SELECTED)}
                  onChange={(e) => toggle([row], e.target.checked)}
                />
                <button
                  type="button"
                  className="sc-job"
                  onClick={() => view(row)}
                  aria-label={'查看 ' + row.company + ' ' + row.title + ' 原文'}
                >
                  <Company name={row.company} />
                  <span className="sc-name">
                    <strong>{row.title}</strong>
                    <small>{[row.company, row.batch, row.city].filter(Boolean).join(' · ')}</small>
                    <small className="ellipsis">{row.quality?.reasons?.[0] || row.quality?.questions?.[0]}</small>
                  </span>
                  <span className="sc-seen">
                    <span className="ellipsis" title={row.pay}>
                      {row.pay || '薪资待核'}
                    </span>
                    <small>{stamp(row.last_seen, true)} 采集</small>
                  </span>
                  <span className="sc-mark">
                    <Badge
                      color={
                        row.status === 'missing'
                          ? 'orange'
                          : row.status === 'unchanged'
                            ? 'grey'
                            : row.status === 'new'
                              ? 'cyan'
                              : 'blue'
                      }
                    >
                      {marks[row.status]}
                    </Badge>
                    <QualityBadge quality={row.quality} />
                    {!row.quality?.state && row.incomplete && <small className="warning">详情不全</small>}
                  </span>
                  <ChevronRight size={15} aria-hidden />
                </button>
              </article>
            ))}
          </div>
          <div className="row wrap-row sc-nav">
            <small className="grow">点岗位查看原文，可跨页勾选 40 岗。疑似下架的岗位只供查看。</small>
            <Button
              small
              icon={ChevronLeft}
              disabled={!offset}
              onClick={() => setOffset(Math.max(0, offset - PER_PAGE))}
            >
              上一页
            </Button>
            <span>
              {1 + offset / PER_PAGE} / {Math.ceil((page?.total ?? 1) / PER_PAGE)}
            </span>
            <Button
              small
              disabled={offset + PER_PAGE >= (page?.total ?? 0)}
              onClick={() => setOffset(offset + PER_PAGE)}
            >
              下一页 <ChevronRight size={14} aria-hidden />
            </Button>
          </div>
        </>
      )}
      {detail && (
        <Modal
          wide
          title={detail.title}
          sub={[detail.company, detail.batch, detail.city].filter(Boolean).join(' · ')}
          close={() => view(undefined)}
          footer={
            <Button
              kind="primary"
              disabled={!marked.has(detail.id) && (!selectable(detail) || selected.length >= MAX_SELECTED)}
              onClick={() => {
                toggle([detail], !marked.has(detail.id))
                view(undefined)
              }}
            >
              {marked.has(detail.id) ? '取消勾选' : '勾选此岗'}
            </Button>
          }
        >
          <div className="stack">
            <div className="row wrap-row">
              <Badge>{marks[detail.status]}</Badge>
              <span>{detail.pay || '薪资未披露'}</span>
              <small>
                原文日期 {detail.source_date || '未披露'} · 最近看到 {stamp(detail.last_seen)} · 版本{' '}
                {detail.version}
                {detail.deadline && ' · 截止 ' + stamp(detail.deadline)}
              </small>
            </div>
            <QualityDetail
              quality={detail.quality}
              source={detail.source}
              published={detail.source_date}
              deadline={detail.deadline}
            />
            <Screening
              item={detail}
              refresh={() => {
                toggle([detail], false)
                view(undefined)
                retry((n) => n + 1)
              }}
            />
            {detail.incomplete && <Notice variant="warn">详情不全，需回查原始招聘要求。</Notice>}
            {detail.status === 'missing' && (
              <Notice variant="warn">连续两轮完整清单未见此岗位，暂停入库，需核实在招状态。</Notice>
            )}
            <JobHistory key={detail.id} job={detail} />
            {detail.common_requirements && (
              <div><strong>公告统一要求</strong><p className="sc-prose">{detail.common_requirements}</p></div>
            )}
            <p className="sc-prose">{detail.jd || '暂缺职位描述'}</p>
            {detail.notes && <p className="sc-prose muted">{detail.notes}</p>}
            <div>
              <strong>
                {sources.find((s) => s.id === detail.source_id)?.name || webHost(detail.source)} · 来源
              </strong>
              <PublicLink url={detail.source} />
            </div>
          </div>
        </Modal>
      )}
      {confirm && (
        <Modal
          title="送入岗位库复核"
          sub={'共 ' + selected.length + ' 岗，包含其他页或筛选条件下勾选的岗位。'}
          close={() => {
            if (!sending) review(false)
          }}
          footer={
            <>
              <Button disabled={sending} onClick={() => review(false)}>
                返回
              </Button>
              <Button
                kind="primary"
                disabled={sending || !!a.busy || stale || !selected.length}
                onClick={sendJobs}
              >
                确认加入岗位库
              </Button>
            </>
          }
        >
          <div className="stack">
            <Notice>只将所选岗位加入本机岗位库。不会生成简历、批准或投递。</Notice>
            {stale && <Notice variant="warn">部分原文已更新，请返回后重新勾选。</Notice>}
            {selected.map((row) => (
              <div className="row sc-review" key={row.id}>
                <div className="grow">
                  <strong>
                    {row.company} · {row.title}
                  </strong>
                  <QualityBadge quality={row.quality} />
                  <small>
                    {[row.city, row.batch, marks[row.status], row.incomplete ? '详情不全' : '']
                      .filter(Boolean)
                      .join(' · ')}
                  </small>
                </div>
                <Button
                  kind="text"
                  small
                  disabled={sending}
                  onClick={() => {
                    toggle([row], false)
                    if (selected.length === 1) review(false)
                  }}
                >
                  移除
                </Button>
              </div>
            ))}
          </div>
        </Modal>
      )}
    </section>
  )
}

function AddSources({ action, busy, close }: { action: Action; busy: boolean; close: () => void }) {
  const [many, batch] = useState(false)
  const [form, set] = useState({
    name: '',
    url: '',
    category: '其他',
    tags: '',
  })
  const [raw, write] = useState('')
  const items = many
    ? raw
        .split(/\r?\n/)
        .filter((line) => line.trim())
        .map((line) => {
          const [name = '', url = '', category = '', ...tags] = line.split(/\t|\|/).map((v) => v.trim())
          return {
            name,
            url,
            category: category || '其他',
            tags: tags.join(' '),
          }
        })
    : [
        {
          name: form.name.trim(),
          url: form.url.trim(),
          category: form.category.trim() || '其他',
          tags: form.tags.trim(),
        },
      ]
  const invalid = items.findIndex(
    (i) =>
      !i.name ||
      i.name.length > 96 ||
      i.category.length > 24 ||
      i.tags.length > 260 ||
      i.url.includes('#') ||
      !/^https:\/\//i.test(i.url) ||
      !webHost(i.url),
  )
  const ok = items.length > 0 && items.length <= 100 && invalid < 0
  return (
    <Modal
      title="登记公开来源"
      close={close}
      sub="保存后自动识别页面类型。登记不会发起联网采集。"
      footer={
        <Button
          kind="primary"
          disabled={!ok || busy}
          onClick={async () => {
            if (await action('add', { items }, '来源已登记，可先试采首页。')) close()
          }}
        >
          保存来源{many ? ' · ' + items.length : ''}
        </Button>
      }
    >
      <div className="stack">
        <Pills
          items={[
            ['single', '单个登记'],
            ['many', '批量粘贴'],
          ]}
          value={many ? 'many' : 'single'}
          label="登记方式"
          change={(m) => batch(m === 'many')}
        />
        {many ? (
          <Field
            label="每行一个来源，最多 100 条"
            help="依次填写企业名称、HTTPS 招聘页、分类和标签，后两项可省略。可从表格复制，或用竖线分隔。"
          >
            <textarea
              rows={7}
              maxLength={300000}
              placeholder="示例科技 | https://example.org/jobs | 制造 | 机器人"
              value={raw}
              onChange={(e) => write(e.target.value)}
            />
          </Field>
        ) : (
          <>
            <Field label="企业或平台名称">
              <input
                maxLength={96}
                value={form.name}
                onChange={(e) => set({ ...form, name: e.target.value })}
              />
            </Field>
            <Field label="公开招聘页">
              <input
                type="url"
                placeholder="https://"
                maxLength={2500}
                value={form.url}
                onChange={(e) => set({ ...form, url: e.target.value })}
              />
            </Field>
            <div className="sc-fields">
              <Field label="分类">
                <input
                  maxLength={24}
                  value={form.category}
                  onChange={(e) => set({ ...form, category: e.target.value })}
                />
              </Field>
              <Field label="标签">
                <input
                  maxLength={260}
                  placeholder="如 机器人 海外业务"
                  value={form.tags}
                  onChange={(e) => set({ ...form, tags: e.target.value })}
                />
              </Field>
            </div>
          </>
        )}
        {items.length > 100 ? (
          <Notice variant="warn">请将待登记来源拆成 100 条以内的小批。</Notice>
        ) : (
          invalid >= 0 &&
          (many || form.url) && (
            <Notice variant="warn">
              {many ? '第 ' + (invalid + 1) + ' 条有误。' : ''}请核对名称、HTTPS 链接和字段长度。
            </Notice>
          )
        )}
        <small>请使用不含 #、登录凭据或私人参数的公开网址。遇到登录或验证要求会暂停该来源。</small>
      </div>
    </Modal>
  )
}

function SourceRows({
  sources,
  chosen,
  select,
  accept,
  search,
}: {
  sources: Source[]
  chosen?: string[]
  select?: (next: string[]) => void
  accept?: (s: Source) => void
  search?: boolean
}) {
  const [query, find] = useState('')
  const [category, group] = useState('')
  const [limit, more] = useState(40)
  const [onlyPicked, filterPicked] = useState(false)
  const some = new Set(chosen)
  const visible =
    onlyPicked && some.size
      ? sources.filter((s) => some.has(s.id))
      : sources.filter(
          (s) =>
            (!category || s.category === category) &&
            query
              .toLowerCase()
              .trim()
              .split(/\s+/)
              .every((q) => names(s).includes(q)),
        )
  const ids = idsOf(accept ? visible.slice(0, limit) : visible.filter(canCollect))
  const checked = ids.length > 0 && ids.every((id) => some.has(id))
  const choose = (keys: string[], on: boolean) => {
    const next = on ? [...new Set([...some, ...keys])] : [...some].filter((id) => !keys.includes(id))
    if (!next.length) filterPicked(false)
    select?.(next)
  }
  return (
    <div className="sc-sourcebox">
      {search && (
        <div className="sc-filters">
          <SearchBox
            hint="搜索企业、标签或网址"
            value={query}
            onChange={(q) => {
              filterPicked(false)
              find(q)
              more(40)
            }}
          />
          <select
            aria-label="按来源分类筛选"
            value={category}
            onChange={(e) => {
              filterPicked(false)
              group(e.target.value)
              more(40)
            }}
          >
            <option value="">全部分类</option>
            {[...new Set(sources.map((s) => s.category).filter(Boolean))].map((c) => (
              <option key={c}>{c}</option>
            ))}
          </select>
        </div>
      )}
      {select && (
        <div className="row wrap-row sc-tools">
          <CheckBox checked={checked} disabled={!ids.length} onChange={(e) => choose(ids, e.target.checked)}>
            {accept ? '全选已显示入口' : '全选匹配来源'} · {ids.length}
          </CheckBox>
          <small className="grow">已选 {some.size} 个</small>
          {!!some.size && search && (
            <Button
              kind="text"
              small
              aria-pressed={onlyPicked}
              onClick={() => {
                filterPicked(!onlyPicked)
                find('')
                group('')
              }}
            >
              {onlyPicked ? '全部来源' : '仅看已选'}
            </Button>
          )}
          {!!some.size && (
            <Button
              kind="text"
              small
              onClick={() => {
                filterPicked(false)
                select([])
              }}
            >
              清空已选
            </Button>
          )}
        </div>
      )}
      {visible.length === 0 && (
        <Empty
          title={sources.length ? '未匹配到来源' : '没有可选来源'}
          desc={sources.length ? '请调整企业、标签或分类。' : '请先登记公开招聘页。'}
        />
      )}
      {visible.slice(0, limit).map((s) => (
        <article className={'sc-source' + (some.has(s.id) ? ' selected' : '')} key={s.id}>
          {select && (
            <input
              type="checkbox"
              aria-label={'选择来源 ' + sourceLabel(s, sources).replaceAll(' · ', ' ')}
              disabled={!accept && !canCollect(s)}
              checked={some.has(s.id)}
              onChange={(e) => choose([s.id], e.target.checked)}
            />
          )}
          <div className="grow">
            <div className="sc-sourceline">
              <div className="grow">
                <strong>{s.name}</strong>{' '}
                <span className="muted">{[s.category, s.tags].filter(Boolean).join(' · ')}</span>
              </div>
              {s.enabled && canCollect(s) && (
                <span className="sc-clock">
                  <Timer size={14} aria-hidden /> 每 {s.hours} 小时
                </span>
              )}
              <Badge color={tone(s.state)}>{states[s.state]}</Badge>
            </div>
            <small>
              {s.adapter} ·{' '}
              {s.extensionId && !s.extensionEnabled
                ? '扩展已停用'
                : !s.extensionId
                  ? '需人工查看'
                  : s.verified
                    ? '页面可读取'
                    : '尚未验证'}
              {s.last_success ? ' · 最近成功 ' + stamp(s.last_success, true) : ''}
              {s.total || s.checked
                ? ' · 本轮 ' + amount(s.checked) + (s.total ? ' / ' + amount(s.total) : '') + ' 岗'
                : ''}
              {resume(s) ? ' · 续查第 ' + s.page + ' 页' : ''}
            </small>
            {s.enabled && canCollect(s) && s.next_at && <small>下次计划 {stamp(s.next_at)}</small>}
            {s.enabled && !canCollect(s) && <small>定时已暂停 · 保留每 {s.hours} 小时的计划</small>}
            {s.error && <small className="warning">{s.error}</small>}
            {s.failures > 0 && (
              <small className="warning">
                连续失败 {s.failures} 次
                {s.failures >= 3 || s.state === 'blocked' ? '，定时采集已暂停，请先重新试采' : ''}
              </small>
            )}
            <PublicLink url={s.url} />
          </div>
          {accept && (
            <Button small onClick={() => accept(s)}>
              核对入口
            </Button>
          )}
        </article>
      ))}
      {visible.length > limit && (
        <Button kind="text" onClick={() => more(limit + 40)}>
          继续显示来源 · 余 {visible.length - limit} 个
        </Button>
      )}
    </div>
  )
}

function Plan({
  data,
  initial,
  config,
  busy,
  action,
  close,
}: {
  data: Status
  initial: { ids: string[]; mode?: Mode }
  config: boolean
  busy: boolean
  action: Action
  close: () => void
}) {
  const available = data.sources.filter(canCollect)
  const [ids, select] = useState(initial.ids)
  const picked = available.filter((s) => ids.includes(s.id))
  const [mode, change] = useState<Mode>(initial.mode ?? 'full')
  const [hours, setHours] = useState(String(picked[0]?.hours || 24))
  const [enabled, enable] = useState(true)
  const invalidHours = !Number.isInteger(Number(hours)) || Number(hours) < 2 || Number(hours) > 720
  const problem = !picked.length
    ? '请选择至少一个来源。'
    : picked.length !== ids.length
      ? '部分来源已变化，请重新选择。'
      : config
        ? enabled && picked.some((s) => !s.verified)
          ? '仅通过试采或完整采集的来源可启用定时。'
          : invalidHours
            ? '间隔须为 2 至 720 的整数小时。'
            : ''
        : mode === 'resume' && picked.some((s) => !resume(s))
          ? '仅待采集、已暂停、部分完成或失败受阻的来源可续查。'
          : ''
  const save = async () => {
    if (problem || busy || data.running) return
    if (config) {
      if (
        await action(
          'config',
          { ids, hours: Number(hours), enabled },
          enabled ? '已保存频率，请在「定时与故障」开启本次定时。' : '已停用所选来源的定时采集。',
        )
      )
        close()
    } else if (
      await action(
        'start',
        { ids, mode, consent: true },
        mode === 'probe' ? '试采已启动，样例见运行记录。' : '采集已启动，可随时暂停。',
      )
    )
      close()
  }
  return (
    <Modal
      wide
      title={config ? '配置定时采集' : '选择采集范围'}
      close={close}
      sub={
        config
          ? '保存后需在「定时与故障」重新开启本次定时。'
          : '仅访问所选公开页面，遇到登录或验证要求即停。不会投递。'
      }
      footer={
        <>
          <span>已选 {picked.length} 个来源</span>
          <Button disabled={busy} onClick={close}>
            取消
          </Button>
          <Button kind="primary" disabled={busy || !!problem || data.running} onClick={save}>
            {config
              ? '保存配置'
              : mode === 'probe'
                ? '确认试采'
                : mode === 'resume'
                  ? '确认续查'
                  : '确认采集'}
          </Button>
        </>
      }
    >
      <div className="stack">
        {config ? (
          <>
            <CheckBox checked={enabled} onChange={(e) => enable(e.target.checked)}>
              为所选来源启用定时采集
            </CheckBox>
            <Field
              label="检查间隔（小时）"
              help="每 2 至 720 小时检查一次，访问受阻或连续失败 3 次时暂停该来源。"
            >
              <input
                type="number"
                min={2}
                max={720}
                step={1}
                value={hours}
                onChange={(e) => setHours(e.target.value)}
              />
            </Field>
          </>
        ) : (
          <>
            <Pills
              label="采集策略"
              items={(Object.keys(modes) as Mode[]).map((k) => [k, modes[k][0]])}
              value={mode}
              change={(v) => change(v as Mode)}
            />
            <Notice>{modes[mode][1]}</Notice>
          </>
        )}
        {problem && (
          <small className={picked.length ? 'warning' : ''} role="status">
            {problem}
          </small>
        )}
        {data.running && <Notice variant="warn">已有采集任务运行中，结束后再试。</Notice>}
        <SourceRows sources={available} chosen={ids} select={select} search />
      </div>
    </Modal>
  )
}

function Logs({ rows }: { rows: Log[] }) {
  const [limit, more] = useState(40)
  return (
    <section className="card sc-panel">
      <Section title="采集日志" num={rows.length}>
        <small>按本地时间倒序，最多展示最近 100 条</small>
      </Section>
      {!rows.length && (
        <Empty icon={History} title="暂无运行记录" desc="试采样例、每页统计与访问障碍会显示在这里。" />
      )}
      {rows.slice(0, limit).map((row, i) => (
        <article className="sc-log" key={i}>
          <div className="row wrap-row">
            <Badge color={tone(row.state)}>{row.state === 'ready' ? '继续翻页' : states[row.state]}</Badge>
            <strong>{row.source}</strong>
            <small>
              {row.at}
              {row.page ? ' · 第 ' + row.page + ' 页' : ''} · {row.seconds} 秒
            </small>
          </div>
          <small>
            读到 {row.read} 岗 · 新增 {row.added} · 变化 {row.changed} · 重复 {row.duplicate}
          </small>
          {row.note && <p>{row.note}</p>}
        </article>
      ))}
      {rows.length > limit && (
        <Button kind="text" onClick={() => more(limit + 40)}>
          显示更早记录
        </Button>
      )}
    </section>
  )
}

export function SearchCenter() {
  const { toast } = useDesk()
  const { view: tab, visit: go } = useSearchNav()
  const [data, setData] = useState<Status>()
  const [error, fail] = useState('')
  const [revision, bump] = useState(0)
  const [working, run] = useState(false)
  const [popup, open] = useState<Popup>()
  const [selection, set] = useState<string[]>([])
  const [candidates, chooseCandidates] = useState<string[]>([])
  const lock = useRef(false)
  const sequence = useRef(0)
  const latest = useRef('')
  const refresh = useCallback(async (force = true) => {
    const seq = ++sequence.current
    try {
      const next = await rpc<Status>('search_status')
      if (sequence.current !== seq) return
      const allowed = new Set(idsOf(next.sources.filter(canCollect)))
      set((old) => old.filter((id) => allowed.has(id)))
      setData(next)
      fail('')
      // Reading status must not repeatedly scan the local index when a timer is idle.
      const token = JSON.stringify([next.total, next.missing, next.changed, next.logs[0], next.running])
      if (force || token !== latest.current) bump((n) => n + 1)
      latest.current = token
    } catch (e) {
      if (sequence.current === seq) fail(message(e))
    }
  }, [])
  useEffect(() => {
    void refresh()
    return () => {
      ++sequence.current
    }
  }, [refresh])
  useEffect(() => {
    if (!data || working || (!data.running && !data.armed)) return
    const id = setTimeout(() => void refresh(false), data.running ? 2200 : 12000)
    return () => clearTimeout(id)
  }, [refresh, data, working, error])
  const action: Action = async (op, body, notice) => {
    if (lock.current) return false
    lock.current = true
    run(true)
    try {
      const answer = await rpc<{ added?: number; disarmed?: boolean; skipped?: number }>('search_' + op, body)
      toast(
        op === 'add' && answer?.added !== undefined
          ? '已登记 ' +
              answer.added +
              ' 个新来源，重复入口已跳过。' +
              (answer.skipped ? '另跳过 ' + answer.skipped + ' 个暂停或退出入口。' : '')
          : notice + (answer?.disarmed ? '本次定时已关闭，请重新确认范围。' : ''),
      )
      if (op === 'add' || op === 'accept' || op === 'accept_batch') {
        go('sources')
        chooseCandidates([])
      }
      if (op === 'start') {
        go(body.mode === 'probe' ? 'logs' : 'sources')
        set([])
      }
      return true
    } catch (e) {
      toast(message(e), true)
      return false
    } finally {
      await refresh()
      lock.current = false
      run(false)
    }
  }
  const sources = useMemo(() => data?.sources.filter((s) => s.state !== 'candidate') ?? [], [data])
  const selected = sources.filter((s) => selection.includes(s.id) && canCollect(s))
  const discover = data?.sources.filter((s) => s.state === 'candidate') ?? []
  const errors = sources.filter(failed)
  const timed = sources.filter((s) => s.enabled && s.verified && canCollect(s))
  const resumable = sources.filter(resume)
  const collect = (list: Source[] = selected, mode: Mode = 'full') =>
    open({ kind: 'start', ids: idsOf(list), mode })
  const close = () => {
    if (!lock.current) open(undefined)
  }
  const unavailable = working || !!data?.running
  const mainPanel = ['results', 'sources', 'logs', 'clock'].includes(tab)
  if (!data)
    return error ? (
      <>
        <SearchBar />
        <Empty title="采集库暂不可用" desc={error}>
          <Button onClick={() => void refresh()}>重新读取</Button>
        </Empty>
      </>
    ) : (
      <Spinner text="正在读取本地搜索记录" />
    )
  return (
    <div className="sc-page">
      <SearchBar>
        {tab !== 'results' && (
          <Button small icon={Inbox} onClick={() => go('results')}>
            查看采集库
          </Button>
        )}
        {mainPanel && (
          <>
            <IconButton
              title="刷新本地记录"
              icon={RefreshCw}
              disabled={working}
              onClick={() => void refresh()}
            />
            {data.running ? (
              <Button
                icon={Pause}
                disabled={working}
                onClick={() => void action('pause', {}, '已请求暂停采集并关闭本次定时。')}
              >
                暂停采集
              </Button>
            ) : (
              <>
                {resumable.length > 0 && (
                  <Button disabled={working} onClick={() => collect(resumable, 'resume')}>
                    断点续查
                  </Button>
                )}
                <Button kind="primary" icon={Play} disabled={working} onClick={() => collect()}>
                  开始采集
                </Button>
              </>
            )}
          </>
        )}
      </SearchBar>
      {(error || data.error) && (
        <div role="alert" className="sc-error">
          <Notice variant="warn">{error ? '刷新未完成，以下是上次读取的数据。' + error : data.error}</Notice>
        </div>
      )}
      {mainPanel && (
        <div className="sc-overview card">
          <div className="sc-metrics">
            {[
              ['本地岗位', data.total],
              ['有变化', data.changed],
              ['疑似下架', data.missing],
              ['登记来源', sources.length],
              ['待核入口', discover.length],
            ].map(([label, n]) => (
              <div key={label}>
                <small>{label}</small>
                <strong>{amount(Number(n))}</strong>
              </div>
            ))}
          </div>
          <CoverageSummary coverage={data.coverage} />
          <div className="sc-state row wrap-row">
            <span role="status">
              <Badge color={data.running ? 'cyan' : 'grey'}>{data.running ? '采集中' : '当前空闲'}</Badge>
            </span>
            <small className="grow">
              {data.running
                ? sources
                    .filter((s) => s.state === 'running')
                    .map((s) => s.name + ' · 第 ' + s.page + ' 页')
                    .join('、') || '正在准备采集'
                : errors.length
                  ? <Button small kind="text" onClick={() => go('logs')}>查看 {errors.length} 个异常来源的运行记录</Button>
                  : '仅在本机保存搜索结果'}
            </small>
            <Button kind="text" small icon={Timer} onClick={() => go('clock')}>
              {data.armed ? '本次定时已开启' : '本次定时未开启'} <ArrowRight size={13} aria-hidden />
            </Button>
          </div>
        </div>
      )}
      {tab === 'results' && (
        <Results
          action={action}
          busy={working}
          data={data}
          sources={sources}
          revision={revision}
          collect={() => collect([])}
          add={() => open({ kind: 'add' })}
        />
      )}
      {tab === 'companies' && <Companies refresh={refresh} />}
      {tab === 'packs' && <Packs refresh={refresh} />}
      {tab === 'notices' && <Notices refresh={refresh} />}
      {tab === 'browser' && <BrowserImport refresh={refresh} />}
      {tab === 'sources' && (
        <section className="card sc-panel">
          <Section title="已登记来源" num={sources.length}>
            <div className="row wrap-row">
              <Button small icon={Plus} disabled={unavailable} onClick={() => open({ kind: 'add' })}>
                登记来源
              </Button>
              <Button
                small
                disabled={unavailable || !selected.length}
                onClick={() => open({ kind: 'config', ids: idsOf(selected) })}
              >
                配置定时
              </Button>
              <Button
                small
                disabled={unavailable || !selected.length}
                onClick={() => collect(selected, 'probe')}
              >
                试采首页
              </Button>
              <Button small kind="soft" disabled={unavailable || !selected.length} onClick={() => collect()}>
                采集所选
              </Button>
            </div>
          </Section>
          <ExtensionInventory
            entries={data.extensions}
            busy={working || !!error}
            change={(entry, restore) => {
              const { id, revision } = entry
              const enabled = restore ? entry.previousEnabled : !entry.enabled
              void action(
                restore ? 'extension_restore' : 'extension_set',
                restore ? { id, revision } : { id, revision, enabled },
                entry.name + (enabled ? '已启用。' : '已停用。'),
              )
            }}
          />
          <SourceRows sources={sources} chosen={selection} select={set} search />
        </section>
      )}
      {tab === 'discover' && (
        <section className="card sc-panel">
          <EmployerLeads action={action} revision={revision} busy={unavailable} />
          <Section title="待核入口" num={discover.length}>
            <Button
              disabled={unavailable || !candidates.length || candidates.length > 100}
              small
              onClick={() => open({ kind: 'batch', rows: discover.filter((s) => candidates.includes(s.id)) })}
            >
              批量核对 · {candidates.length} / 100
            </Button>
          </Section>
          {discover.length ? (
            <SourceRows
              sources={discover}
              chosen={candidates}
              select={chooseCandidates}
              accept={(item) => open({ kind: 'accept', item })}
              search
            />
          ) : (
            <Empty
              icon={Telescope}
              title="暂无新入口"
              desc="采集中发现的候选入口会在此等待核对，不会自动访问。"
            />
          )}
        </section>
      )}
      {tab === 'clock' && (
        <div className="stack">
          <section className="card sc-panel">
            <Section title="定时采集" num={timed.length}>
              <div className="row wrap-row">
                <Button small disabled={unavailable} onClick={() => open({ kind: 'config', ids: [] })}>
                  配置频率
                </Button>
                <Button
                  small
                  kind={data.armed ? '' : 'primary'}
                  disabled={unavailable || (!timed.length && !data.armed)}
                  onClick={() =>
                    data.armed
                      ? void action('arm', { armed: false, consent: true }, '本次定时已关闭。')
                      : open({ kind: 'arm' })
                  }
                >
                  {data.armed ? '关闭本次定时' : '开启本次定时'}
                </Button>
              </div>
            </Section>
            <p className="muted">
              每个来源先通过试采或完整采集，再设置频率。本次定时仅在工作台运行且解锁期间有效，连续失败 3
              次后暂停对应来源。
            </p>
            {timed.length > 0 && <SourceRows sources={timed} />}
          </section>
          <section className="card sc-panel">
            <Section title="异常来源" num={errors.length}>
              {errors.some(resume) && (
                <Button small disabled={unavailable} onClick={() => collect(errors.filter(resume), 'resume')}>
                  续查异常来源
                </Button>
              )}
            </Section>
            {errors.length ? (
              <SourceRows sources={errors} />
            ) : (
              <Empty icon={Inbox} title="暂无故障记录" desc="受阻的来源会保留上次成功时间和失败原因。" />
            )}
          </section>
        </div>
      )}
      {tab === 'logs' && <Logs rows={data.logs} />}
      {popup?.kind === 'batch' && (
        <Modal
          wide
          title="确认候选入口"
          sub="请逐项核对域名和企业归属。需要改名的入口请单独核对。登记后不会自动采集。"
          close={close}
          footer={
            <Button
              kind="primary"
              disabled={unavailable || !popup.rows.length}
              onClick={async () => {
                if (
                  await action(
                    'accept_batch',
                    { ids: idsOf(popup.rows), consent: true },
                    '已登记核对过的来源。',
                  )
                )
                  open(undefined)
              }}
            >
              确认登记 {popup.rows.length} 个入口
            </Button>
          }
        >
          <div className="stack">
            {popup.rows.map((r) => (
              <div key={r.id}>
                <b>{r.name}</b> · {r.tags}
                <PublicLink url={r.url} />
              </div>
            ))}
          </div>
        </Modal>
      )}
      <small className="sc-footnote">
        搜索缓存仅保存在本机，不随工作台备份迁移。已送入岗位库的内容随原资料库备份。
      </small>
      {popup?.kind === 'add' && <AddSources action={action} busy={unavailable} close={close} />}
      {(popup?.kind === 'start' || popup?.kind === 'config') && (
        <Plan
          data={data}
          action={action}
          busy={working}
          initial={popup}
          config={popup.kind === 'config'}
          close={close}
        />
      )}
      {popup?.kind === 'accept' && (
        <Modal
          title="核对新入口"
          close={close}
          footer={
            <Button
              kind="primary"
              disabled={unavailable}
              onClick={async () => {
                if (
                  await action(
                    'accept',
                    { id: popup.item.id, name: popup.item.name.trim() },
                    '已加入来源库，可先试采首页。',
                  )
                )
                  close()
              }}
            >
              采纳入口
            </Button>
          }
        >
          <div className="stack">
            <Field
              label="核对招聘主体"
              help="默认沿用发现入口的来源名称。跨企业、公告或子公司请改为实际招聘单位。"
            >
              <input
                maxLength={96}
                value={popup.item.name}
                onChange={(e) => open({ ...popup, item: { ...popup.item, name: e.target.value } })}
              />
            </Field>
            <small>{popup.item.tags}</small>
            <PublicLink url={popup.item.url} />
            <Notice>请核对企业名称和网址。采纳只登记来源，不会自动开启定时采集。</Notice>
          </div>
        </Modal>
      )}
      {popup?.kind === 'arm' && (
        <Modal
          title="开启本次定时采集"
          close={close}
          sub="工作台解锁期间会按计划访问以下公开来源。锁定或退出后停止。"
          footer={
            <Button
              kind="primary"
              disabled={unavailable || !timed.length}
              onClick={async () => {
                if (await action('arm', { armed: true, consent: true }, '本次定时已开启。')) close()
              }}
            >
              确认开启
            </Button>
          }
        >
          <SourceRows sources={timed} />
        </Modal>
      )}
    </div>
  )
}
