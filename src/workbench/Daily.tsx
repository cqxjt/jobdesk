import { useCallback, useEffect, useRef, useState } from 'react'
import {
  CalendarClock,
  ChevronDown,
  Download,
  ExternalLink,
  FileText,
  Pause,
  Play,
  RefreshCw,
  Settings2,
} from 'lucide-react'
import { rpc, type Page } from '../data'
import { CompanyExit, CoverageSummary, EmployerGroups, QualityBadge, QualityDetail, QualityFilter } from '../search/Quality'
import { byFreshness, freshnessText, verdict, type Coverage, type Quality } from '../search/qualityData'
import { SearchBar, searchFilters, searchMatcher, useSearchNav } from './SearchNav'
import {
  Badge,
  Button,
  CheckBox,
  Empty,
  Modal,
  Notice,
  SearchBox,
  Section,
  Spinner,
  useDesk,
} from '../shared'
import './daily.css'

type Entry = {
  id: string
  company: string
  title: string
  city: string
  pay: string
  published: string
  batch: string
  first: boolean
  rank: { grade: string; why: string[]; risk: string[] }
  quality?: Quality
  known: string | null
  draft: boolean
  past?: boolean
  note: string
}
type Site = {
  name: string
  enabled: boolean
  excluded: boolean
  status: null | {
    count: number
    ok: boolean
    at: string
    msg: string
    error: string
    paused: boolean
    page?: number
    terms: [string, number][]
  }
}
type Progress = { busy: boolean; progress: string; paused: boolean }
type Report = Progress & {
  coverage?: Coverage
  sites: Site[]
  stamp: string
  end: string
  count: number
  rows: Entry[]
  past: Entry[]
  ignored: Record<string, string>
  scheduled: boolean
  pin: boolean
}
type Detail = {
  quality?: Quality
  notes?: string
  jd: string
  source: string
  first: string
  deadline: string
  keyword: string
}
const main = (j: Entry) => ['待核', '优先看'].includes(j.rank.grade)
const msg = (e: unknown) => (typeof e === 'string' ? e : '未能读取每日搜岗，请稍后刷新。')
const args = (j: Entry, s: Report) => ({ id: j.id, stamp: s.stamp })

export function Daily() {
  const a = useDesk()
  const [data, set] = useState<Report>(),
    [error, fail] = useState(''),
    [saving, busy] = useState(false)
  const { view: viewKey, visit } = useSearchNav()
  const { group = '', pay = false, fresh = false, limit = 20, quality = '', history = false } =
    a.page.dailyFilters ?? {}
  const query = a.page.query ?? ''
  function change(delta: Page['dailyFilters'], term = query) {
    a.go(
      searchFilters(a.page, { query: term, dailyFilters: { group, pay, fresh, history, quality, ...delta } }),
      true,
    )
  }
  const [modal, show] = useState<'ignored' | ''>(''),
    [view, open] = useState<{ j: Entry; word: boolean }>()
  const serial = useRef(0),
    starting = useRef(false)
  const reload = useCallback(async () => {
    const n = ++serial.current
    try {
      const r = await rpc<Report>('daily_view')
      if (n === serial.current) {
        set(r)
        fail('')
      }
    } catch (e) {
      if (n === serial.current) fail(msg(e))
    }
  }, [])
  useEffect(() => {
    void reload()
    return () => {
      serial.current++
    }
  }, [reload])
  useEffect(() => {
    if (!data) return
    let live = true
    const check = async () => {
      if (starting.current || !live) return
      try {
        const status = await rpc<Progress & { end: string }>('daily_progress')
        if (!live) return
        if ((data.busy && !status.busy) || status.end !== data.end) {
          if (status.end !== data.end) open(undefined)
          await reload()
          return
        }
        if (
          status.busy !== data.busy ||
          status.progress !== data.progress ||
          status.paused !== data.paused
        )
          set((prev) => prev && { ...prev, ...status })
      } catch (e) {
        if (live) fail(msg(e))
      }
    }
    const timer = window.setInterval(check, data.busy ? 2200 : 20000)
    window.addEventListener('focus', check)
    return () => {
      live = false
      window.clearInterval(timer)
      window.removeEventListener('focus', check)
    }
  }, [data, reload])
  async function action(op: string, fields: Record<string, unknown> = {}) {
    if (starting.current) return
    starting.current = true
    busy(true)
    try {
      // Changes affecting exit decisions must refresh the shared learned view too.
      if (op === 'daily_ignore' || (op === 'daily_control' && fields.action === 'restore')) {
        if (!(await a.call(op, fields))) return
      } else await rpc(op, fields)
      if (op === 'daily_run') {
        set((x) => x && { ...x, busy: true, progress: '正在启动本机采集' })
        return
      }
      if (op === 'daily_ignore') open(undefined)
      await reload()
    } catch (e) {
      a.toast(msg(e), true)
    } finally {
      busy(false)
      starting.current = false
    }
  }
  const ctl = (actionName: string, fields: Record<string, unknown> = {}) =>
    action('daily_control', { action: actionName, ...fields })
  if (!data)
    return error ? (
      <>
        <SearchBar />
        <Empty title="每日搜岗未能加载" desc={error}>
          <Button onClick={reload}>重试</Button>
        </Empty>
      </>
    ) : (
      <Spinner />
    )
  const { rows, sites, past } = data,
    drafts = [...rows.filter((j) => j.draft), ...past],
    top = rows.filter(main),
    rules = a.desk.rules
  if (viewKey === 'plan')
    return (
      <div className="daily">
        <SearchBar>
          <Button small onClick={() => visit('companies')}>
            管理退出企业
          </Button>
        </SearchBar>
        {error && <Notice variant="warn">{error}</Notice>}
        {data.pin && <Notice variant="warn">已设置工作台口令，后台搜岗暂停。</Notice>}
        <section className="card day-plan">
          <Section title="每日采集范围" num={sites.length}>
            <small>按已授权入口和断点采集，失败或受限不计作无岗。</small>
          </Section>
          <CoverageSummary coverage={data.coverage} daily />
          <div className="day-filter">
            <b>{data.scheduled ? '本机计划　每天 09:30' : '手动搜岗'}</b>
            <Button
              small
              disabled={saving}
              icon={data.paused ? Play : Pause}
              onClick={() => ctl(data.paused ? 'resume' : 'pause')}
            >
              {data.paused ? '恢复搜岗' : '暂停搜岗'}
            </Button>
          </div>
          <small>
            {data.scheduled ? '登录 Windows 后运行，错过后自动补跑。' : ''}
            暂停保留上次结果。退出的企业需在企业管理中恢复。
          </small>
          {sites.map((s) => (
            <div key={s.name} className="day-line">
              <div>
                <div className="day-site-summary">
                  <b>{s.name}</b>
                  <Badge
                    color={
                      s.excluded || !s.enabled
                        ? 'grey'
                        : s.status?.paused || s.status?.error || s.status?.ok === false
                          ? 'orange'
                          : s.status?.ok
                            ? 'cyan'
                            : 'grey'
                    }
                  >
                    {s.excluded
                      ? '企业已退出'
                      : !s.enabled
                        ? '已停用'
                        : s.status?.paused
                          ? '已暂停'
                          : s.status?.msg || '待运行'}
                  </Badge>
                  <span>{s.status?.ok ? s.status.count + ' 条' : '数量待核'}</span>
                </div>
                <small>
                  {[
                    s.status?.at,
                    s.status?.page && '第 ' + s.status.page + ' 页',
                    s.status?.terms?.map(([t, n]) => t + ' ' + n).join(' / '),
                    s.status?.error,
                  ]
                    .filter(Boolean)
                    .join(' · ')}
                </small>
              </div>
              <Button
                small
                disabled={s.excluded || saving || data.busy}
                onClick={() =>
                  ctl('site', {
                    name: s.name,
                    enabled: !s.enabled || s.status?.paused === true,
                  })
                }
              >
                {!s.enabled || s.status?.paused ? '启用' : '停用'}
              </Button>
            </div>
          ))}
        </section>
      </div>
    )
  const activeGroup = group || (rows.some((j) => j.quality?.state) ? 'all' : 'main')
  const newCount = rows.filter((j) => !j.known && j.first).length,
    excluded = rows.filter((j) => j.rank.grade === '排除').length,
    verified = rows.filter((j) => verdict(j.quality) === 'recommended')
  const groups: [string, string, number?][] = [
    ['current', '本轮全部', rows.length],
    ['main', '待复核', top.length],
    ['gap', '条件缺口', rows.filter((j) => j.rank.grade === '条件缺口').length],
    ['draft', '简历草稿', drafts.length],
    ['all', '未排除', rows.length - excluded],
    ['excluded', '已排除', excluded],
  ]
  function filter(j: Entry) {
    if (activeGroup === 'current') return true
    if (activeGroup === 'main') return main(j)
    if (activeGroup === 'gap') return j.rank.grade === '条件缺口'
    if (activeGroup === 'draft') return j.draft
    if (activeGroup === 'excluded') return j.rank.grade === '排除'
    return j.rank.grade !== '排除'
  }
  const matches = searchMatcher(query)
  const matching = (activeGroup === 'draft' ? drafts : rows).filter(
    (j) =>
      (!pay || /\d/.test(j.pay)) &&
      (!fresh || j.first) &&
      matches([
        j.title,
        j.city,
        j.company,
        j.batch,
        j.pay,
        j.published,
        j.rank.grade,
        ...j.rank.risk,
        ...j.rank.why,
      ]),
  )
  const filtered = matching.filter((j) => filter(j) && (!quality || verdict(j.quality) === quality))
  const { recent, history: previous } = byFreshness(filtered)
  const folded = !history && !query && activeGroup !== 'draft'
  const list = folded ? recent : [...recent, ...previous]
  const reset = () => change({ fresh: false, pay: false, quality: '', group: '', history: false }, '')
  return (
    <div className="daily">
      <SearchBar>
        <Button icon={Settings2} onClick={() => visit('plan')}>
          每日设置
        </Button>
        <Button
          icon={RefreshCw}
          kind="primary"
          disabled={saving || data.busy || data.paused || data.pin}
          onClick={() => action('daily_run')}
        >
          {data.busy ? '搜岗中' : '立即搜岗'}
        </Button>
      </SearchBar>
      {error && (
        <Notice variant="warn">
          {error}{' '}
          <Button small onClick={reload}>
            刷新
          </Button>
        </Notice>
      )}
      {data.busy ? (
        <Spinner text={data.progress || '正在搜岗，完成前显示上次结果'} />
      ) : (
        data.progress && <Notice variant="warn">{data.progress}</Notice>
      )}
      {data.coverage?.previousResults && (
        <Notice variant="warn">最近一次采集未替换岗位。核验范围对应最近尝试，岗位与下方数量来自上次保留结果。</Notice>
      )}
      <div className="card day-head">
        <div className="day-stats">
          {[
            [data.count, data.coverage?.previousResults ? '上次采集' : '本轮采集'],
            [rows.length, '可查看记录'],
            [verified.length, '已核实推荐'],
            [newCount, '首见且未入库'],
            [rows.filter((j) => j.draft).length, '已有草稿'],
          ].map(([v, k]) => (
            <div
              key={k}
              title={k === '首见且未入库' ? '首见数量包含线索和待核记录' : undefined}
            >
              <strong>{v}</strong>
              <small>{k}</small>
              {k === '已核实推荐' && (
                <small>其中首见 {verified.filter((j) => j.quality?.freshness === 'new').length}</small>
              )}
            </div>
          ))}
        </div>
        <CoverageSummary coverage={data.coverage} daily />
        <div className="day-schedule">
          <CalendarClock size={17} />
          <b>
            {data.pin
              ? '口令保护，后台暂停'
              : data.paused
                ? '已暂停'
                : data.scheduled
                  ? '每天 09:30'
                  : '按需运行'}
          </b>
          <span>
            {data.end ? '最近更新 ' + data.end : '尚无更新，点击立即搜岗开始。'} ·
            不调用模型，不投递
          </span>
          <Button small kind="text" onClick={() => a.go({ tab: 'settings' })}>
            求职偏好
          </Button>
        </div>
      </div>
      {!data.coverage?.previousResults && (
        <EmployerGroups rows={list} open={(j) => open({ j, word: false })} showEmpty />
      )}
      <div className="day-filter">
        <select aria-label="初筛与草稿对照" value={activeGroup} onChange={(e) => change({ group: e.target.value, quality: '' })}>
          {groups.map(([key, title, total]) => (
            <option key={key} value={key}>{key === 'current' || key === 'draft' ? title : '初筛 · ' + title} ({total})</option>
          ))}
        </select>
        <Button kind="text" small onClick={() => show('ignored')}>
          已忽略 {Object.keys(data.ignored).length}
        </Button>
        <SearchBox
          value={query}
          onChange={(q) => change({}, q)}
          hint="岗位、企业或城市，如 产品 运营 +上海"
        />
        <CheckBox checked={fresh} onChange={(e) => change({ fresh: e.currentTarget.checked })}>
          本轮首见
        </CheckBox>
        <CheckBox checked={pay} onChange={(e) => change({ pay: e.currentTarget.checked })}>
          有数字薪资
        </CheckBox>
        {(query || pay || fresh || quality || group || history) && (
          <Button small kind="text" onClick={reset}>
            清除
          </Button>
        )}
      </div>
      <QualityFilter
        values={matching.map((j) => j.quality)}
        value={quality}
        scope={activeGroup === 'draft' ? '草稿分类' : '本轮分类'}
        allActive={activeGroup === 'current' || activeGroup === 'draft'}
        change={(quality) => change({ quality, group: activeGroup === 'draft' ? 'draft' : 'current' })}
      />
      {!!previous.length && !query && activeGroup !== 'draft' && (
        <Button small kind="text" onClick={() => change({ history: !history })}>
          {folded ? '展开' : '收起'}历史记录 · {previous.length}
        </Button>
      )}
      <p className="muted day-meta">
        {[
          rules.year + ' 届',
          rules.cities || '城市不限',
          rules.floor ? '目标固定底薪 ' + rules.floor + ' 元以上' : '',
          '薪资区间不等于底薪',
          '按首次发现、变更优先展示',
        ]
          .filter(Boolean)
          .join(' · ')}
      </p>
      <div className="card day-results">
        {!list.length && (
          <Empty
            title={filtered.length ? '历史记录已折叠' : '此范围暂无岗位'}
            desc={filtered.length ? '可展开历史记录查看。' : '可调整筛选范围，或到采集库查询其他来源。'}
          >
            <Button onClick={() => visit('results')}>在采集库中查找</Button>
          </Empty>
        )}
        {list.slice(0, limit).map((j) => (
          <article key={j.id}>
            <div className="day-info">
              <button className="day-title" onClick={() => open({ j, word: !!j.past })}>
                {j.title}
              </button>
              <div>{[j.company, j.city, j.batch].filter(Boolean).join(' · ')}</div>
              <small>
                {[j.published || '日期待核', j.known ? '岗位库已有' : '', j.first ? '本轮首见' : freshnessText[j.quality?.freshness || '']]
                  .filter(Boolean)
                  .join(' · ')}
              </small>
            </div>
            <div>
              <strong>{j.pay || '薪资未列'}</strong>
              <div>
                <QualityBadge quality={j.quality} />
              </div>
            </div>
            <div className="day-reasons">
              <b>{(j.quality?.reasons?.length ? j.quality.reasons : j.rank.why).slice(0, 3).join(' · ') || '按原文核对'}</b>
              <small>
                {(j.quality?.questions?.length ? j.quality.questions : j.rank.risk)
                  .filter((x) => x !== '正式库已有')
                  .slice(0, 3)
                  .join(' · ')}
              </small>
            </div>
            <div className="day-actions">
              {!j.past && (
                <Button small onClick={() => open({ j, word: false })}>
                  查看岗位
                </Button>
              )}
              {j.draft && (
                <Button small icon={FileText} kind="text" onClick={() => open({ j, word: true })}>
                  简历草稿
                </Button>
              )}
            </div>
          </article>
        ))}
        {limit < list.length && (
          <Button icon={ChevronDown} kind="text" onClick={() => change({ limit: limit + 30 })}>
            加载更多
          </Button>
        )}
      </div>
      {view && (
        <Preview
          key={view.j.id}
          j={view.j}
          data={data}
          word={view.word}
          close={() => open(undefined)}
          ignore={() => action('daily_ignore', args(view.j, data))}
        />
      )}
      {modal === 'ignored' && (
        <Modal
          title="本轮岗位 · 已忽略"
          sub="恢复此岗的忽略决定，已结束或企业已退出的岗位仍受原规则保护。"
          close={() => show('')}
        >
          {!Object.keys(data.ignored).length && <Empty title="还没有忽略的岗位" />}
          {Object.entries(data.ignored).map(([id, name]) => (
            <div className="day-line" key={id}>
              {name}
              <Button small disabled={saving} onClick={() => ctl('restore', { id })}>
                恢复
              </Button>
            </div>
          ))}
        </Modal>
      )}
    </div>
  )
}

function Preview({
  j,
  data,
  word,
  close,
  ignore,
}: {
  j: Entry
  data: Report
  word: boolean
  close: () => void
  ignore: () => void
}) {
  const a = useDesk(),
    [mode, show] = useState(word),
    [detail, set] = useState<Detail>(),
    [text, body] = useState(''),
    [err, fail] = useState('')
  const [consent, agree] = useState(false)
  const quality = detail?.quality ?? j.quality
  const canAdd = !quality?.conflict && (!detail || Array.from(detail.jd.trim()).length >= 4) &&
    (quality?.state ? !['expired', 'ineligible', 'exited', 'lead'].includes(quality.state) : j.rank.grade !== '排除')
  useEffect(() => {
    let alive = true
    fail('')
    const load = async () => {
      if (mode) {
        const r = await rpc<{ text: string }>('daily_word', args(j, data))
        if (alive) body(r.text)
      } else {
        const r = await rpc<Detail>('daily_detail', args(j, data))
        if (alive) set(r)
      }
    }
    load().catch((e) => {
      if (alive) fail(msg(e))
    })
    return () => {
      alive = false
    }
  }, [j, data.stamp, mode])
  async function add() {
    if (!consent || !detail || !canAdd || err) return
    const res = await a.call('daily_add', { ...args(j, data), consent }, '已保存到岗位库，待核实')
    if (res?.id) a.go({ ...a.page, job: res.id })
  }
  return (
    <Modal
      title={j.past ? '往期草稿 · 本轮未收录' : mode ? '定制简历草稿' : j.title}
      sub={j.company + '　·　' + (mode ? j.title : j.city)}
      close={close}
      wide
      footer={
        <>
          {!mode && (
            <Button kind="text" onClick={ignore}>
              忽略此岗
            </Button>
          )}
          {j.draft && !j.past && (
            <Button onClick={() => show(!mode)}>{mode ? '返回岗位' : '预览简历'}</Button>
          )}
          {mode ? (
            <Button
              icon={Download}
              disabled={!text}
              kind="primary"
              onClick={() => a.call('daily_export', args(j, data), 'Word 已另存')}
            >
              另存 Word
            </Button>
          ) : (
            <>
              <Button icon={ExternalLink} onClick={() => a.call('daily_open', args(j, data))}>
                官网原文
              </Button>
              {j.known ? (
                <Button kind="primary" onClick={() => a.go({ ...a.page, job: j.known! })}>
                  查看库内记录
                </Button>
              ) : (
                canAdd && (
                  <Button kind="primary" disabled={!consent || !detail || !!err} onClick={add}>
                    加入岗位库
                  </Button>
                )
              )}
            </>
          )}
        </>
      }
    >
      {err ? (
        <Notice variant="warn">{err}</Notice>
      ) : mode ? (
        text ? (
          <>
            <Notice>只预览文字。另存 Word 可保留原排版，不更改岗位已绑定的简历。</Notice>
            <div className="day-text">{text}</div>
          </>
        ) : (
          <Spinner />
        )
      ) : detail ? (
        <>
          <div className="day-filter">
            <b>{j.pay || '薪资待核'}</b>
            {j.batch}　{j.published || '日期未知'}　
            {detail.keyword ? '关键词「' + detail.keyword + '」' : '公开列表'}
            <CompanyExit company={j.company} />
          </div>
          <QualityDetail
            quality={quality}
            source={detail.source}
            firstSeen={detail.first}
            published={j.published}
            deadline={detail.deadline}
          />
          <small>初筛对照 · {j.rank.grade}　{[...j.rank.why, ...j.rank.risk].join(' · ')}</small>
          <p className="day-note">{j.note}</p>
          {detail.notes && <p className="day-note">{detail.notes}</p>}
          <div className="day-text">{detail.jd || '尚缺岗位原文'}</div>
          {!j.known && canAdd && (
            <CheckBox checked={consent} onChange={(e) => agree(e.currentTarget.checked)}>
              已核对岗位，保存到岗位库待核实，不投递
            </CheckBox>
          )}
        </>
      ) : (
        <Spinner />
      )}
    </Modal>
  )
}
