import { useState } from 'react'
import { Plus, Pause, Play, RotateCcw, Search } from 'lucide-react'
import { Badge, Button, CheckBox, Modal, Notice, SearchBox, Section, useDesk } from './shared'
import { goJob, webHost } from './data'
import { AutoWorkers } from './workers'
import { SearchBar } from './workbench/SearchNav'
import './queue.css'

type Source = {
  id: string
  name: string
  category: string
  url: string
  tags: string
  origin: string
  active: boolean
  last: string
}
type Report = {
  page: number
  at: string
  client: string
  date: string
  url: string
  status: string
  note: string
  proof: string
  read: number
  added: number
  duplicate: number
  rejected: number
  drafts: number
  seconds: number
  jobs: string[]
  links: string[]
  changes: string[]
}
type Task = {
  id: string
  name: string
  url: string
  method: string
  category: string
  page: number
  status: string
  attempts: number
  client: string
  expires: number
  coverage?: { scope: string; checked: number; total: number; cursor: string } | null
  pages: Report[]
}
type Round = {
  id: string
  at: string
  mode: string
  paused: boolean
  closed: boolean
  drafts: boolean
  tasks: Task[]
}
type Scheduling = {
  sources: Source[]
  discoveries: Source[]
  current: Round | null
  history: {
    id: string
    total: number
    at: string
    completed: number
    read: number
    added: number
  }[]
}

const states: Record<string, string> = {
  ready: '待领取',
  running: '检索中',
  completed: '已查完',
  failed: '失败',
  partial: '部分查到',
  blocked: '受阻',
  expired: '已超时',
  invalid: '入口失效',
}
const categories = ['央国企', '大厂', '其他']
const group = (x: Source) => (x.category === '招聘软件' ? x.name : x.category)
const stateOf = (t: Task) =>
  t.status === 'running' && t.expires * 1000 <= Date.now() ? 'expired' : t.status
const modeLabel = (m: string) => (m === 'incremental' ? '增量更新' : '全量复查')
function ReportDetail({ p }: { p: Report }) {
  const a = useDesk()
  return (
    <div className="queue-report">
      <strong>
        第 {p.page} 页 · {states[p.status]} · {p.client} · {p.seconds} 秒
      </strong>
      <span>
        {p.at}　读到 {p.read} 条，新增 {p.added}，重复 {p.duplicate}，当时排除 {p.rejected}，备稿{' '}
        {p.drafts}
      </span>
      <span>
        {p.note}
        {p.proof && ' · ' + p.proof}
      </span>
      <small>{p.url}</small>
      {p.changes.map((m, i) => (
        <span key={i}>{m}</span>
      ))}
      {p.jobs.map((id, i) => {
        const j = a.desk.jobs.find((x) => x.id === id)
        return (
          <div className="wrap-row" key={i}>
            {j && (
              <Button small onClick={() => goJob(a, j)}>
                {j.company} · {j.title}
              </Button>
            )}
            <small>{p.links[i]}</small>
          </div>
        )
      })}
    </div>
  )
}

function Progress({ r }: { r: Round }) {
  const a = useDesk()
  const [stop, setStop] = useState(false)
  const [filter, setFilter] = useState('')
  const completed = r.tasks.filter((t) => t.status === 'completed').length
  const running = r.tasks.filter((t) => stateOf(t) === 'running').length
  const ready = r.tasks.filter((t) => stateOf(t) === 'ready').length
  const pages = r.tasks.flatMap((t) => t.pages)
  const checked = pages.filter((p) => ['completed', 'partial'].includes(p.status))
  const count = (field: 'read' | 'added' | 'duplicate' | 'drafts' | 'rejected') =>
    pages.reduce((n, p) => n + p[field], 0)
  const jobs = new Set(pages.flatMap((p) => p.jobs))
  const stats = a.desk.learned as { rows: Record<string, { bucket: string }> }
  const pending = [...jobs].filter((id) =>
    ['watch', 'observe'].includes(stats.rows[id]?.bucket),
  ).length
  const change = (op: string) => a.call('queue_' + op, { round: r.id })
  const chosen = r.tasks.filter((t) => !filter || stateOf(t) === filter)
  return (
    <div className="card queue-active">
      <Section title={r.closed ? '上轮结果' : r.paused ? '已暂停' : '本轮进度'}>
        <span className="muted">
          {modeLabel(r.mode)} · {r.at}
        </span>
        {!r.closed && (
          <>
            <Button
              small
              icon={r.paused ? Play : Pause}
              onClick={() => change(r.paused ? 'resume' : 'pause')}
            >
              {r.paused ? '继续本轮' : '暂停'}
            </Button>
            <Button small onClick={() => setStop(true)}>
              结束本轮
            </Button>
          </>
        )}
        <Button
          small
          kind="soft"
          onClick={() => a.go({ tab: 'search', searchView: 'saved', scope: 'open' })}
        >
          查看岗位
        </Button>
      </Section>
      <div className="queue-track">
        <span style={{ width: (100 * completed) / r.tasks.length + '%' }} />
      </div>
      <div className="wrap-row">
        <strong>
          {completed} / {r.tasks.length} 个来源已查完
        </strong>
        <span>
          {running} 检索中 · {ready} 待领取 · {r.tasks.length - completed - running - ready} 需续查
        </span>
      </div>
      <div className="queue-totals">
        {[
          [
            '查到来源',
            r.tasks.filter((t) => t.pages.some((p) => ['completed', 'partial'].includes(p.status)))
              .length,
          ],
          ['回传批次', checked.length],
          ['原始岗位', count('read')],
          ['新增', count('added')],
          ['重复', count('duplicate')],
          ['信息差异', pages.reduce((n, p) => n + p.changes.length, 0)],
          ['待核实', pending],
          ['当前排除', [...jobs].filter((id) => stats.rows[id]?.bucket === 'excluded').length],
          ['已备稿', count('drafts')],
        ].map(([label, n]) => (
          <div key={label}>
            <span>{label}</span>
            <b>{n}</b>
          </div>
        ))}
      </div>
      {r.tasks.some((t) => t.coverage) && (
        <div className="queue-inventory">
          <strong>官网清单核查进度</strong>
          <small>按本次公开清单记录。与历次交回批数、加入岗位库的条数分别统计。</small>
          {r.tasks
            .filter((t) => t.coverage)
            .map((t) => (
              <div key={t.id}>
                <div className="row space wrap-row">
                  <b>{t.name}</b>
                  <span>
                    {t.coverage!.checked} / {t.coverage!.total} 条 · {t.coverage!.scope}
                  </span>
                </div>
                <progress
                  aria-label={t.name + '清单进度'}
                  max={t.coverage!.total || 1}
                  value={t.coverage!.checked}
                />
                {t.coverage!.cursor && <small>下一步　{t.coverage!.cursor}</small>}
              </div>
            ))}
        </div>
      )}
      {!r.closed && r.paused && (
        <div className="stack">
          <CheckBox
            checked={r.drafts}
            onChange={(e) =>
              a.call('queue_drafts', { round: r.id, drafts: e.currentTarget.checked })
            }
          >
            续查时为合格岗位准备初稿
          </CheckBox>
          <small>继续会自动重排部分查到的来源。受阻、失败或失效的入口请单独复查。</small>
        </div>
      )}
      {!r.closed && <AutoWorkers />}
      {!r.closed && !r.paused && !running && !ready && (
        <Notice>
          未获得新岗位、续页或有效进度的来源已停下，避免反复查同一页。可重新排队交给其他模型，受阻的来源请先核对入口。
        </Notice>
      )}
      <div className="wrap-row">
        <b>来源与查证记录</b>
        <select aria-label="筛选进度" value={filter} onChange={(e) => setFilter(e.target.value)}>
          <option value="">全部进度</option>
          {Object.entries(states).map(([code, name]) => (
            <option key={code} value={code}>
              {name} · {r.tasks.filter((t) => stateOf(t) === code).length}
            </option>
          ))}
        </select>
        <small className="muted">访问障碍单列，模型报告仍需核实。调用费用以模型方账单为准。</small>
      </div>
      <div className="queue-scroll">
        {chosen.map((t) => {
          const status = stateOf(t)
          const last = t.pages.at(-1)
          return (
            <div key={t.id} className="queue-task">
              <details>
                <summary>
                  <strong>{t.name}</strong>　<Badge>{states[status]}</Badge>　{t.client || t.method}{' '}
                  ·{' '}
                  {status === 'running'
                    ? '正在查第 ' + t.page + ' 批'
                    : '已回传 ' + t.pages.length + ' 批'}
                  {last && ' · ' + last.note.slice(0, 44)}
                </summary>
                <small>
                  {t.method} · {t.url}　已领取 {t.attempts} 次
                </small>
                {t.pages.map((p, i) => (
                  <ReportDetail p={p} key={i} />
                ))}
              </details>
              {!r.closed && !['ready', 'completed'].includes(status) && (
                <Button
                  small
                  icon={RotateCcw}
                  onClick={() =>
                    a.call(
                      'queue_retry',
                      { round: r.id, id: t.id, attempts: t.attempts },
                      '保留已查记录，等待重新领取',
                    )
                  }
                >
                  {status === 'running' ? '收回任务' : '重新排队'}
                </Button>
              )}
            </div>
          )
        })}
      </div>
      {stop && (
        <Modal
          title="结束本轮搜岗？"
          close={() => setStop(false)}
          footer={
            <Button
              kind="primary"
              onClick={async () => {
                if (await change('stop')) setStop(false)
              }}
            >
              确认结束
            </Button>
          }
        >
          <p>
            已查记录与岗位保留，正在执行的任务不能再交回。本轮还有 {r.tasks.length - completed}{' '}
            个来源未完成。想稍后继续可选择暂停。
          </p>
        </Modal>
      )}
    </div>
  )
}

function AddSource({ close }: { close: () => void }) {
  const a = useDesk()
  const [name, setName] = useState(''),
    [category, setCategory] = useState('其他'),
    [url, setUrl] = useState(''),
    [tags, setTags] = useState('')
  return (
    <Modal
      title="登记入口"
      sub="仅保存公开的招聘页面。不要粘贴含登录凭证的链接。"
      close={close}
      footer={
        <Button
          kind="primary"
          disabled={!name.trim() || !url.trim()}
          onClick={async () => {
            if (await a.call('queue_add', { name, url, tags, category }, '已加入来源库')) close()
          }}
        >
          保存入口
        </Button>
      }
    >
      <div className="queue-form">
        <label>
          企业或平台名称
          <input maxLength={96} value={name} onChange={(e) => setName(e.target.value)} />
        </label>
        <label>
          入口类型
          <select value={category} onChange={(e) => setCategory(e.target.value)}>
            {[...categories, '招聘软件'].map((x) => (
              <option key={x}>{x}</option>
            ))}
          </select>
        </label>
        <label>
          公开招聘页面
          <input
            type="url"
            placeholder="https://"
            value={url}
            onChange={(e) => setUrl(e.target.value)}
          />
        </label>
        <label>
          行业与业务标签
          <input maxLength={260} value={tags} onChange={(e) => setTags(e.target.value)} />
        </label>
      </div>
    </Modal>
  )
}

export function QueuePage() {
  const a = useDesk()
  const q = a.desk.scheduling as Scheduling
  const round = q.current && Array.isArray(q.current.tasks) ? q.current : null
  const [category, setCategory] = useState('全部'),
    [query, setQuery] = useState(''),
    [ids, setIds] = useState<string[]>([])
  const [mode, setMode] = useState('full'),
    [drafts, setDrafts] = useState(true),
    [popup, setPopup] = useState('')
  const [all, setAll] = useState(false)
  const active = round && !round.closed
  const filtered = q.sources.filter(
    (x) =>
      (category === '全部' || group(x) === category) &&
      [x.name, x.tags, x.url].join(' ').toLowerCase().includes(query.trim().toLowerCase()),
  )
  const selected = ids
    .map((id) => q.sources.find((x) => x.id === id && x.active))
    .filter((x): x is Source => !!x)
  const available = filtered.filter((x) => x.active)
  const isAll = available.length > 0 && available.every((x) => ids.includes(x.id))
  const choose = (rows: Source[], on: boolean) =>
    setIds((old) =>
      on
        ? [...new Set([...old, ...rows.map((x) => x.id)])]
        : old.filter((id) => !rows.some((x) => x.id === id)),
    )
  const clients = a.desk.mcp.clients.filter((x) => x.access === 'write')
  const close = () => setPopup('')
  const allowDrafts = a.desk.mode === 'review'
  const launch = async () => {
    if (
      await a.call(
        'queue_start',
        { mode, drafts: allowDrafts && drafts, sources: selected.map((x) => x.id) },
        '本轮已建立，等待模型领取',
      )
    ) {
      close()
      setIds([])
      setAll(false)
      setQuery('')
      setCategory('全部')
      document.querySelector('.queue-page')?.scrollIntoView({ block: 'start' })
    }
  }
  const actions = (
    <Button
      kind="primary"
      icon={Search}
      disabled={!!active || !selected.length}
      onClick={() => setPopup('preview')}
    >
      预览本轮
    </Button>
  )
  return (
    <div className="stack queue-page">
      <SearchBar>
        <Button small onClick={() => a.open({ kind: 'prompt', purpose: 'search' })}>
          单次检索
        </Button>
        <Button small onClick={() => a.go({ tab: 'manager', section: 'mcp' })}>
          模型连接 · {clients.length}
        </Button>
        {active ? (
          <Button small onClick={() => a.go({ tab: 'lab' })}>
            模型训练
          </Button>
        ) : (
          actions
        )}
      </SearchBar>
      {round && <Progress key={round.id} r={round} />}
      {!!q.discoveries.length && (
        <div className="card queue-active">
          <Section title="新发现的入口 · 核对后用于下轮" num={q.discoveries.length} />
          {q.discoveries.map((x) => (
            <div className="queue-task" key={x.id}>
              <div className="grow">
                <strong>
                  {x.name} · {x.category}
                </strong>
                <p>
                  {x.origin}　{x.url}
                </p>
              </div>
              <Button small onClick={() => a.call('queue_dismiss', { id: x.id })}>
                忽略
              </Button>
              <Button small kind="soft" onClick={() => a.call('queue_keep', { id: x.id })}>
                加入来源库
              </Button>
            </div>
          ))}
        </div>
      )}
      <div className="card queue-active">
        <Section title="招聘官网与平台" num={q.sources.length}>
          <Button small icon={Plus} onClick={() => setPopup('add')}>
            登记入口
          </Button>
        </Section>
        <div className="wrap-row queue-groups">
          {[
            '全部',
            ...categories,
            ...new Set(q.sources.filter((x) => x.category === '招聘软件').map(group)),
          ].map((g) => (
            <Button
              key={g}
              small
              kind={category === g ? 'soft' : ''}
              aria-pressed={category === g}
              onClick={() => {
                setCategory(g)
                setAll(false)
              }}
            >
              {g} · {q.sources.filter((x) => g === '全部' || group(x) === g).length}
            </Button>
          ))}
        </div>
        <div className="wrap-row">
          <SearchBox
            hint="搜索企业、平台或标签"
            value={query}
            onChange={(s) => {
              setQuery(s)
              setAll(false)
            }}
          />
          <CheckBox
            checked={isAll}
            disabled={!!active || !available.length}
            onChange={(e) => choose(available, e.target.checked)}
          >
            全选筛选结果 · {available.length}
          </CheckBox>
          {selected.length > 0 && (
            <Button small onClick={() => setIds([])}>
              清空已选 · {selected.length}
            </Button>
          )}
        </div>
        {!!selected.length && (
          <div className="queue-picked">
            已选 {selected.length} 个入口　
            {selected
              .slice(0, 6)
              .map((x) => x.name)
              .join('、')}
            {selected.length > 6 ? ' …' : ''}
          </div>
        )}
        <div className="queue-sources">
          {filtered.slice(0, all ? undefined : 12).map((x) => (
            <article className={ids.includes(x.id) ? 'picked' : ''} key={x.id}>
              <label title={x.url}>
                <input
                  type="checkbox"
                  aria-label={'选择 ' + x.name}
                  disabled={!!active || !x.active}
                  checked={ids.includes(x.id) && x.active}
                  onChange={(e) => choose([x], e.target.checked)}
                />
                <div>
                  <strong>{x.name}</strong> <span>{x.category}</span>
                  <small>{x.tags || '公开入口'}</small>
                  <small>
                    {webHost(x.url)} · {x.last ? x.last.slice(0, 10) : '尚未查过'}
                  </small>
                </div>
              </label>
              <button
                type="button"
                disabled={!!active}
                aria-label={(x.active ? '停用 ' : '启用 ') + x.name}
                onClick={async () => {
                  if (await a.call('queue_toggle', { id: x.id, active: !x.active }))
                    choose([x], false)
                }}
              >
                {x.active ? '停用' : '启用'}
              </button>
            </article>
          ))}
        </div>
        {filtered.length === 0 && (
          <p className="muted">未匹配到入口。可清空搜索或登记新的公开页面。</p>
        )}
        {filtered.length > 12 && (
          <Button small onClick={() => setAll(!all)}>
            {all ? '收起列表' : '展开全部 ' + filtered.length + ' 个入口'}
          </Button>
        )}
        {active ? (
          <p className="muted">本轮已固定范围。可先登记其他来源，结束本轮后再选。</p>
        ) : (
          <div className="wrap-row">
            <span className="grow muted">
              已选 {selected.length} 个来源 · 同一模型一次查一个任务，不限整轮搜索次数。
            </span>
            <Button kind="soft" disabled={!selected.length} onClick={() => setPopup('preview')}>
              检查已选范围
            </Button>
          </div>
        )}
      </div>
      {!!q.history.length && (
        <details className="card queue-active">
          <summary>历史批次 · {q.history.length}</summary>
          {q.history.map((h) => (
            <p key={h.id}>
              {h.at}　查完 {h.completed} / {h.total} 个来源　读到 {h.read} 条　新增 {h.added} 条
            </p>
          ))}
        </details>
      )}
      {popup === 'add' && <AddSource close={close} />}
      {popup === 'preview' && (
        <Modal
          title="预览本轮"
          sub={'将查询 ' + selected.length + ' 个来源，每个来源单独记录进度。'}
          close={close}
          footer={
            <Button
              kind="primary"
              disabled={!selected.length || !!active || !!a.busy}
              onClick={launch}
            >
              启动本轮
            </Button>
          }
        >
          <div className="stack">
            <div className="queue-scroll">
              {selected.map((x) => (
                <div className="queue-task" key={x.id}>
                  <div>
                    <b>{x.name}</b> · {x.category}
                    {x.category === '招聘软件' ? ' · 可能需登录，受阻时暂停' : ''}
                    <small>{x.url}</small>
                  </div>
                  <Button small onClick={() => choose([x], false)}>
                    移除
                  </Button>
                </div>
              ))}
            </div>
            <div className="wrap-row">
              {['full', 'incremental'].map((m) => (
                <Button
                  key={m}
                  kind={mode === m ? 'soft' : ''}
                  aria-pressed={mode === m}
                  onClick={() => setMode(m)}
                >
                  {modeLabel(m)}
                </Button>
              ))}
            </div>
            <p className="muted">
              {mode === 'full'
                ? '尽量查到各入口末页，另查相邻岗位和跨行业机会。'
                : '从上次完整查询时间查新增和变化，没查完过的入口按全量查。'}{' '}
              搜索端不接收历史评分。
            </p>
            <b>协作连接　{clients.map((c) => c.name).join('、') || '暂未连接'}</b>
            <p>
              启动后，可运行本机模型或由授权的 MCP
              客户端领取。领取时提供公开入口、翻页进度、毕业届别、本科专业、城市、薪资偏好和能力限制。请核对公开链接，勿输入私人资料。
            </p>
            <CheckBox
              checked={allowDrafts && drafts}
              disabled={!allowDrafts}
              onChange={(e) => setDrafts(e.target.checked)}
            >
              {allowDrafts ? '为合格岗位在本地准备初稿，供我审核' : '手动模式仅收集岗位'}
            </CheckBox>
            <Notice>不会自动投递、发信或批准岗位。</Notice>
          </div>
        </Modal>
      )}
    </div>
  )
}
