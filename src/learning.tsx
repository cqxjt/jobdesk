import { useState } from 'react'
import { Star, Settings2, RotateCw, Undo2, ArrowRight, ShieldAlert } from 'lucide-react'
import { goJob, jobName, money, stamp, type Job, type Desk } from './data'
import {
  Badge,
  Button,
  CheckBox,
  Company,
  Empty,
  Field,
  Modal,
  More,
  Notice,
  Pills,
  SearchBox,
  Section,
  useDesk,
} from './shared'
import { SearchBar, searchFilters, searchMatcher } from './workbench/SearchNav'
import { CompanyExit, EmployerGroups, QualityBadge, QualityDetail, QualityFilter } from './search/Quality'
import { verdict, type Quality } from './search/qualityData'
import './learning.css'

type Vote = {
  id: string
  job: string
  company: string
  kind: string
  stars: number
  reasons: string[]
  note: string
  scope: string
  at: string
  learn: boolean
  active: boolean
}
type Delta = Record<string, number>
type Profile = {
  frozen: boolean
  base: number[]
  seen: Delta
  delta: Delta
  votes: Vote[]
  history: {
    at: string
    context: string
    before: Delta
    after: Delta
    rule: number
    jobs: string[]
    votes: string[]
  }[]
}
type Detail = {
  quality?: Quality
  lane: string
  segment: string
  bucket: string
  why: string
  weights: number[]
  points: (number | null)[]
  details: string[]
  low: number
  high: number
  priority: number
  base: number
  seen: number
  applied: string[]
}
type Index = {
  error?: string
  rows: Record<string, Detail>
  causes: string[]
  mix: string[]
  original: string[]
}
const labels = ['方向', '项目支撑', '应届友好', '固定底薪', '工作地点', '岗位名额']
const lanes = ['熟悉', '相邻', '探索']
const kinds = ['偏好', '纠错', '风险']
const riskName = (job: Job) => (job as Job & { risk?: { grade?: string } }).risk?.grade
const profile = (d: Desk) => d.learning as Profile
const index = (d: Desk) => d.learned as Index
const votes = (d: Desk, j: Job) => profile(d).votes.filter((v) => v.active && v.job === j.id)
const color = (v: string) => (v === '熟悉' ? 'blue' : v === '相邻' ? 'purple' : 'cyan')
const interval = (r: Detail) => (r.low === r.high ? r.low + ' 分' : r.low + '–' + r.high + ' 分')
const deltas = (d: Delta) =>
  Object.entries(d)
    .map(([label, v]) => label + ' ' + (v > 0 ? '+' : '') + v)
    .join('、') || '无微调'

function Rate({ job, close }: { job: Job; close: () => void }) {
  const a = useDesk(),
    old = votes(a.desk, job).find((v) => v.kind === '偏好')
  const [kind, setKind] = useState('偏好'),
    [stars, setStars] = useState(old?.stars ?? 0)
  const [selected, select] = useState(old?.reasons || []),
    [scope, setScope] = useState(old?.scope || '本岗')
  const [notes, setNotes] = useState<Record<string, string>>(() =>
    Object.fromEntries(votes(a.desk, job).map((v) => [v.kind, v.note])),
  )
  const [version] = useState(job.version)
  const note = notes[kind] || '',
    pref = kind === '偏好',
    risk = kind === '风险'
  const causes = index(a.desk).causes
  const save = async () => {
    const result = await a.call(
      'learn_rate',
      {
        id: job.id,
        version,
        stars: pref ? stars : 3,
        kind,
        note,
        reasons: pref ? selected : [],
        scope: pref ? scope : '本岗',
      },
      risk ? '已列入风险复核' : pref ? '评价已保存在本机' : '纠错已记录，等待核实',
    )
    if (result) close()
  }
  return (
    <Modal
      title="评价岗位"
      sub={jobName(job)}
      close={close}
      footer={
        <>
          <Button onClick={close}>取消</Button>
          <Button kind="primary" disabled={!!a.busy || (pref ? !stars : !note.trim())} onClick={save}>
            {risk ? '提交风险复核' : '保存反馈'}
          </Button>
        </>
      }
    >
      <div className="stack learn-form">
        <Pills
          label="反馈类型"
          items={kinds.map((x, i) => [x, ['评价推荐', '信息纠错', '风险举报'][i]])}
          value={kind}
          change={setKind}
        />
        {pref ? (
          <>
            <div className="learn-stars" role="group" aria-label="推荐满意度">
              {[1, 2, 3, 4, 5].map((n) => (
                <button
                  key={n}
                  type="button"
                  aria-label={n + ' 星'}
                  aria-pressed={n === stars}
                  onClick={() => setStars(n)}
                >
                  <Star
                    size={26}
                    fill={n <= stars ? 'currentColor' : 'none'}
                    className={n <= stars ? 'filled' : ''}
                  />
                </button>
              ))}
              <strong>
                {['点击星星评分', '很不满意', '不太喜欢', '一般', '比较喜欢', '非常满意'][stars]}
              </strong>
            </div>
            <div>
              <h3>
                {stars > 3 ? '满意的方面' : stars && stars < 3 ? '不满意的方面' : '选择评价原因'} · 可多选
              </h3>
              <div className="learn-tags">
                {causes.map((reason) => (
                  <button
                    type="button"
                    key={reason}
                    aria-pressed={selected.includes(reason)}
                    onClick={() =>
                      select(
                        selected.includes(reason)
                          ? selected.filter((s) => s !== reason)
                          : [...selected, reason],
                      )
                    }
                  >
                    {reason}
                  </button>
                ))}
              </div>
            </div>
            <Field
              label="本次评价直接影响"
              help="默认只调整本岗排序。同类按所选的具体工作内容匹配，不屏蔽整个行业。"
            >
              <select value={scope} onChange={(e) => setScope(e.target.value)}>
                <option value="本岗">仅此岗位</option>
                <option value="公司">同名企业的岗位</option>
                <option value="同类">同类工作内容</option>
              </select>
            </Field>
          </>
        ) : (
          <Notice variant={risk ? 'warn' : 'info'}>
            {risk
              ? '仅在本机标记此岗并暂停备稿，交由本人复核。不会向公司或平台发送举报。'
              : '请注明原文与误判之处。纠错单独记录，不降低个人偏好，也不替你更改招聘原文。'}
          </Notice>
        )}
        {kind === '纠错' && (
          <div className="learn-tags" role="group" aria-label="纠错原因">
            {['条件判断错误', '原文过期'].map((reason) => (
              <button type="button" key={reason} aria-pressed={note.startsWith('【' + reason + '】')}
                disabled={note.replace(/^【(条件判断错误|原文过期)】/, '').length + reason.length + 2 > 650}
                onClick={() => setNotes({ ...notes, [kind]: '【' + reason + '】' +
                  note.replace(/^【(条件判断错误|原文过期)】/, '') })}>
                {reason}
              </button>
            ))}
          </div>
        )}
        <Field label={pref ? '其他问题（可选）' : risk ? '风险事实与依据' : '需要核实的具体内容'}>
          <textarea
            value={note}
            maxLength={650}
            rows={3}
            placeholder={
              pref ? '例如，对产品演示有兴趣，不想做陌生电话获客' : '请说明具体情况，避免填入私人联系方式。'
            }
            onChange={(e) => setNotes({ ...notes, [kind]: e.target.value })}
          />
        </Field>
        <small>
          {pref
            ? profile(a.desk).frozen
              ? '当前已冻结学习，仅保存个人评价。'
              : '同一原因跨 3 家企业、2 轮搜索才可能微调同类排序。没有评分不扣分。'
            : ''}{' '}
          每岗每类只保留一条有效反馈，可撤销。
        </small>
      </div>
    </Modal>
  )
}

export function QuickFeedback({ job }: { job: Job }) {
  const a = useDesk(),
    [open, setOpen] = useState(false)
  if (!a.desk.learned) return null
  const list = votes(a.desk, job),
    current = list.find((v) => v.kind === '偏好')
  return (
    <>
      <button
        type="button"
        className={'learn-quick' + (list.length ? ' scored' : '')}
        title={'评价 ' + jobName(job)}
        aria-label={'评价 ' + jobName(job)}
        onClick={() => setOpen(true)}
      >
        <Star size={15} fill={current ? 'currentColor' : 'none'} />
        {current ? current.stars + ' 星' : '评价'}
      </button>
      {open && <Rate job={job} close={() => setOpen(false)} />}
    </>
  )
}

function VoteHistory({ list }: { list: Vote[] }) {
  const a = useDesk()
  return (
    <div>
      {list.map((v) => (
        <div key={v.id} className="learn-vote">
          <div className="grow">
            <strong>
              {v.kind === '偏好' ? v.stars + ' 星 · ' + v.scope : v.kind} · {v.company}
            </strong>
            <small>
              {a.desk.jobs.find((j) => j.id === v.job)?.title}　{stamp(v.at)}{' '}
              {v.active ? '' : ' · 已撤销或更新'}
            </small>
            <div className="wrap">{[v.reasons.join('、'), v.note].filter(Boolean).join(' · ')}</div>
          </div>
          {v.active && (
            <Button
              small
              kind="text"
              icon={Undo2}
              onClick={() => a.call('learn_undo', { id: v.id }, '反馈已撤销，已按有效评价重新计算')}
            >
              撤销
            </Button>
          )}
        </div>
      ))}
    </div>
  )
}
function SavedEvidence({ job, quality }: { job: Job; quality?: Quality }) {
  return (
    <QualityDetail
      quality={quality}
      source={job.source}
      published={job.source_date}
      deadline={job.deadline}
      fixed={job.salary}
    />
  )
}
export function Feedback({ job }: { job: Job }) {
  const a = useDesk(),
    r = index(a.desk)?.rows[job.id]
  if (!r) return null
  const list = votes(a.desk, job),
    h = index(a.desk)
  return (
    <section className="card learn-card">
      <Section title="匹配与反馈">
        <QuickFeedback job={job} />
      </Section>
      <SavedEvidence job={job} quality={r.quality} />
      <div className="row wrap-row">
        <Badge color={color(r.lane)}>{r.lane}</Badge>
        <strong>{interval(r)}</strong>
        <small>{r.why}</small>
      </div>
      <p className="muted learn-space">
        {r.bucket === 'open'
          ? h.mix.includes(job.id)
            ? '偏好轮换 · ' + r.lane + '方向'
            : '本轮未排入前十，按展示历史、不同企业和方向轮换。'
          : '核实或更新后重新评估。'}{' '}
        {r.applied.join(' · ')}
      </p>
      <details className="learn-space">
        <summary>评分依据与不确定项</summary>
        {labels.map((label, i) => (
          <div className="learn-point" key={label}>
            <strong>{label}</strong>
            <span>
              {r.points[i] == null ? '待核' : (Number(r.points[i]) * r.weights[i]) / 2} / {r.weights[i]}
            </span>
            <small>{r.details[i]}</small>
          </div>
        ))}
        <small>
          未知项目形成分数区间。项目关键词仅作对照，不证明具备相关经验；匹配分不代表录取概率。批次扩招和集团规模不能替代本岗位名额。
        </small>
      </details>
      {!!list.length && <VoteHistory list={list} />}
    </section>
  )
}

function Options({ close }: { close: () => void }) {
  const a = useDesk(),
    p = profile(a.desk)
  const [base, setBase] = useState(p.base),
    [frozen, freeze] = useState(p.frozen)
  const total = base.reduce((m, v) => m + v, 0)
  return (
    <Modal
      title="排序与学习设置"
      sub="只影响岗位展示，不会改变搜索范围或投递权限"
      close={close}
      footer={
        <>
          <Button onClick={close}>取消</Button>
          <Button
            kind="primary"
            disabled={total !== 100 || base.some((v) => !Number.isInteger(v) || v < 0 || v > 100)}
            onClick={async () => {
              if (await a.call('learn_config', { base, frozen }, '已保存排序设置')) close()
            }}
          >
            保存设置
          </Button>
        </>
      }
    >
      <div className="stack">
        <div className="learn-fields">
          {labels.map((x, i) => (
            <Field key={x} label={x}>
              <input
                type="number"
                value={base[i]}
                min={0}
                max={100}
                onChange={(e) => setBase(base.map((n, k) => (k === i ? Number(e.target.value) : n)))}
              />
            </Field>
          ))}
        </div>
        <div className="space">
          <strong>共 {total} / 100 分</strong>
          <Button small onClick={() => setBase([25, 20, 20, 15, 10, 10])}>
            恢复默认权重
          </Button>
        </div>
        <CheckBox checked={frozen} onChange={(e) => freeze(e.target.checked)}>
          冻结自动学习，暂停同类微调
        </CheckBox>
        <Notice>
          同一原因至少来自三家企业、两次岗位搜索，且没有相反反馈才微调。每增加三家企业调整 2 点，最多偏离 5
          点。直接评价本岗仍然保留，冻结时新增反馈不参与自动学习。
        </Notice>
        <small>
          在列表开启“忽略历史偏好”可以查看未使用任何评分的排序。搜索条件、个人信息、硬性排除、企业风险和投递权限始终不受微调影响。
        </small>
      </div>
    </Modal>
  )
}
function Sample({ original = false }: { original?: boolean }) {
  const a = useDesk(),
    h = index(a.desk)
  const list = original ? h.original : h.mix
  const byId = new Map(a.desk.jobs.map((j) => [j.id, j]))
  return (
    <div className="learn-grid">
      {list.map((id) => {
        const job = byId.get(id),
          row = h.rows[id]
        return job && row ? (
          <button type="button" key={id} title={jobName(job)} onClick={() => goJob(a, job)}>
            <div className="row">
              <Badge dot={false} color={color(row.lane)}>
                {row.lane}
              </Badge>
              <small className="ellipsis">{job.company}</small>
            </div>
            <strong className="ellipsis">{job.title}</strong>
            <QualityBadge quality={row.quality} />
          </button>
        ) : null
      })}
    </div>
  )
}
export function LearningShelf() {
  const a = useDesk(),
    h = index(a.desk)
  if (!h) return null
  const watch = Object.values(h.rows).filter((x) => x.bucket === 'watch').length
  const observe = Object.values(h.rows).filter((x) => x.bucket === 'observe').length
  return (
    <section className="card learn-shelf">
      <Section title="库内匹配">
        <div className="row">
          {h.mix.length > 0 && (
            <Button small kind="text" icon={RotateCw} onClick={() => a.call('learn_rotate')}>
              换一组
            </Button>
          )}
          <More
            page={{
              tab: 'search',
              searchView: 'saved',
              scope: h.mix.length ? 'open' : watch || !observe ? 'watch' : 'observe',
            }}
          >
            查看全部
          </More>
        </div>
      </Section>
      {h.mix.length ? (
        <Sample />
      ) : (
        <small>
          暂无参与偏好轮换的岗位。
          {watch || observe ? watch + ' 个待核，' + observe + ' 个观察。' : '可从岗位搜索开始。'}
        </small>
      )}
    </section>
  )
}
export function LearningPage() {
  const a = useDesk(),
    h = index(a.desk),
    p = profile(a.desk),
    [edit, setEdit] = useState(false),
    [raw, setRaw] = useState(false)
  const page = a.page,
    scope = page.scope || 'mix',
    order = page.section || 'rank',
    query = page.query || '',
    quality = page.savedQuality || ''
  const [limit, setLimit] = useState(36)
  const change = (value: Partial<typeof page>) => {
    setLimit(36)
    a.go(searchFilters(page, value), true)
  }
  if (!h || !p)
    return (
      <>
        <SearchBar />
        <Empty title="请重新打开新版工作台" />
      </>
    )
  const counts = (k: string) => Object.values(h.rows).filter((r) => r.bucket === k).length
  const display = raw ? h.original : h.mix
  const matches = searchMatcher(query)
  const matching = a.desk.jobs.filter(
    (j) =>
      h.rows[j.id] && (scope === 'all' || scope === 'mix' || h.rows[j.id].bucket === scope) &&
      matches([j.company, j.title, j.city, j.direction, j.notes, j.batch, j.jd, j.pay]),
  )
  const eligible = matching.filter((job) => !quality || verdict(h.rows[job.id].quality) === quality)
  const weight = (id: string) => (raw ? h.rows[id].base : h.rows[id].priority)
  eligible.sort((x, y) => {
    if (order === 'new') return y.added.localeCompare(x.added)
    if (order === 'expiry') return (x.deadline || 'z').localeCompare(y.deadline || 'z')
    if (order === 'seen') return h.rows[x.id].seen - h.rows[y.id].seen
    return weight(y.id) - weight(x.id)
  })
  if (order === 'lanes') {
    const grouped = new Map<string, Job[]>()
    for (const j of eligible) {
      const segment = h.rows[j.id].segment
      const group = grouped.get(segment) || []
      group.push(j)
      grouped.set(segment, group)
    }
    const groups = [...grouped.values()]
    let cur = 0
    for (let i = 0; i < Math.max(...groups.map((g) => g.length)); i++)
      for (const group of groups) if (group[i]) eligible[cur++] = group[i]
  }
  const quantity = (lane: string) => display.filter((id) => h.rows[id]?.lane === lane).length
  const diff = h.mix.filter((id) => !h.original.includes(id)).length
  const old = Object.values(h.rows).filter((r) => r.bucket === 'open' && !r.seen).length
  const coverage = (key: 'company' | 'segment') => {
    const pick = (j: Job) => (key === 'company' ? j.company : h.rows[j.id].segment)
    const known = new Set(a.desk.jobs.filter((j) => h.rows[j.id]?.seen).map(pick))
    const fresh = a.desk.jobs.filter(
      (j) => h.rows[j.id]?.bucket === 'open' && !known.has(pick(j)) && pick(j) !== '领域待核',
    )
    return (
      new Set(fresh.filter((j) => display.includes(j.id)).map(pick)).size +
      ' / ' +
      new Set(fresh.map(pick)).size
    )
  }
  return (
    <>
      <SearchBar>
        <Button icon={Settings2} onClick={() => setEdit(true)}>
          排序与学习
        </Button>
      </SearchBar>
      {h.error && <Notice>当前评分不可用，岗位已保留。{h.error}</Notice>}
      <div className="filter-bar">
        <Pills
          label="库内分类"
          value={scope}
          change={(scope) => change({ scope, savedQuality: '', query: scope === 'mix' || scope === 'learning' ? '' : query })}
          items={[
            ['mix', '偏好轮换', h.mix.length],
            ['all', '全库核对', Object.keys(h.rows).length],
            ['open', '参与排序', counts('open')],
            ['watch', '待核', counts('watch')],
            ['observe', '观察', counts('observe')],
            ['excluded', '排除与截止', counts('excluded')],
            ['history', '已投及归档', counts('history')],
            ['learning', '评价记录', p.votes.filter((x) => x.active).length],
          ]}
        />
      </div>
      {scope === 'learning' ? (
        <div className="stack">
          <section className="card">
            <Section title={p.frozen ? '自动学习已冻结' : '有限自主学习'}>
              <Button kind="text" onClick={() => setEdit(true)}>
                调整设置
              </Button>
            </Section>
            <p>满足重复偏好条件的调整　{deltas(p.delta)}</p>
            <small>下方可查看或撤销个人反馈。纠错和举报不参与兴趣学习。</small>
            {p.history.length > 0 && (
              <details className="learn-space">
                <summary>查看调整历史 · {p.history.length} 次</summary>
                {p.history.map((entry, i) => (
                  <div key={i} className="stack-item">
                    <small>
                      {stamp(entry.at)} · {entry.context}
                    </small>
                    <div>
                      {deltas(entry.before)} → {deltas(entry.after)}
                    </div>
                    <small>
                      规则 v{entry.rule} · 关联 {entry.votes.length} 条评价 · 影响 {entry.jobs.length} 岗
                    </small>
                    {entry.jobs.length > 0 && (
                      <details>
                        <summary>关联岗位</summary>
                        {entry.jobs
                          .map((id) => a.desk.jobs.find((j) => j.id === id))
                          .map(
                            (j) =>
                              j && (
                                <Button key={j.id} kind="text" small onClick={() => goJob(a, j)}>
                                  {jobName(j)}
                                </Button>
                              ),
                          )}
                      </details>
                    )}
                  </div>
                ))}
              </details>
            )}
          </section>
          <section className="card">
            {p.votes.length ? (
              <VoteHistory list={[...p.votes].reverse()} />
            ) : (
              <Empty title="还没有评价" desc="任何岗位都可以评分、纠错或反馈风险。" />
            )}
          </section>
        </div>
      ) : (
        <>
          <div className="filter-bar">
            <CheckBox checked={raw} onChange={(e) => setRaw(e.target.checked)}>
              忽略历史偏好
            </CheckBox>
            {scope === 'mix' ? (
              <Button
                small
                disabled={!h.mix.length}
                icon={RotateCw}
                onClick={() => a.call('learn_rotate', { original: raw })}
              >
                换一组
              </Button>
            ) : (
              <>
                <SearchBox value={query} onChange={(query) => change({ query })} />
                <select
                  aria-label="岗位顺序"
                  value={order}
                  onChange={(e) => change({ section: e.target.value })}
                >
                  <option value="rank">按已知匹配度</option>
                  <option value="new">最新入库</option>
                  <option value="expiry">最早截止</option>
                  <option value="lanes">领域轮换</option>
                  <option value="seen">最久未展示</option>
                </select>
              </>
            )}
          </div>
          <QualityFilter scope={scope === 'mix' ? '全库核对' : '当前范围'}
            values={matching.map((job) => h.rows[job.id].quality)} value={quality}
            change={(savedQuality) => change({ scope: scope === 'mix' ? 'all' : scope, savedQuality })} />
          <EmployerGroups
            rows={eligible.map((job) => ({
              id: job.id, company: job.company, title: job.title, quality: h.rows[job.id].quality, job,
            }))}
            open={(row) => goJob(a, row.job)}
          />
          {scope === 'mix' ? (
            <div className="stack">
              <section className="card">
                <Section title="偏好轮换分布">
                  <div className="row">
                    {lanes.map((k) => (
                      <Badge key={k} color={color(k)}>
                        {k} {quantity(k)}
                      </Badge>
                    ))}
                  </div>
                </Section>
                {display.length ? (
                  <>
                    <Sample original={raw} />
                    <small className="learn-space">
                      偏好分数只用于轮换排序。资格与在招情况请查看各岗的核对结果。
                    </small>
                  </>
                ) : (
                  <Empty title="暂无可轮换岗位" desc="可查看待核岗位的缺项、原文和条件。">
                    <Button icon={ArrowRight} onClick={() => change({ scope: 'watch' })}>
                      查看待核岗位
                    </Button>
                  </Empty>
                )}
              </section>
              <section className="card">
                <Section title="方向覆盖">
                  <More click={() => change({ scope: 'open', section: 'seen' })}>最久未展示</More>
                </Section>
                <p>
                  {old} 个参与排序的岗位尚未轮换。与原始权重对比，本轮名单有 {diff} 个不同岗位。
                </p>
                <small>
                  新企业入选 {coverage('company')} 家，按岗位名称和方向识别的新领域入选 {coverage('segment')}{' '}
                  个。即使连续给同类岗位高分，也会保留探索位置。
                  {p.frozen ? '自动学习已冻结。' : '若新方向连续两轮因学习减少，将暂停微调。'}
                </small>
              </section>
            </div>
          ) : (
            <section className="card">
              {scope === 'watch' && (
                <div className="row learn-warning">
                  <ShieldAlert size={17} />
                  关键条件或企业信息有待核实，低分和底薪未披露不会单独触发排除。
                </div>
              )}
              {!eligible.length && <Empty title="暂无符合条件的岗位" />}
              {eligible.slice(0, limit).map((job) => {
                const r = h.rows[job.id],
                  risk = riskName(job)
                return (
                  <div key={job.id} className="learn-item">
                    <button type="button" className="learn-open" onClick={() => goJob(a, job)}>
                      <Company name={job.company} />
                      <div className="grow">
                        <strong className="ellipsis">
                          {job.company} · {job.title}
                        </strong>
                        <small className="ellipsis">
                          {job.city || '城市待核'} · {money(job.salary)} ·{' '}
                          {r.quality?.reasons?.[0] || job.check.hard.join('、') || r.why}
                          {job.deadline ? ' · ' + stamp(job.deadline) + ' 截止' : ''}
                        </small>
                      </div>
                      <div>
                        <QualityBadge quality={r.quality} />
                        <small>{!risk || risk === 'unknown' ? '风险待核' : risk + ' 级'}</small>
                      </div>
                      <div className="learn-score">
                        <strong>{raw ? r.base + ' 分' : interval(r)}</strong>
                        <small>{raw ? '原始已知分' : r.applied.length ? '排序有微调' : '偏好匹配'}</small>
                      </div>
                    </button>
                    <QuickFeedback job={job} />
                    <details className="sq-review">
                      <summary>原文与判断依据 · {r.lane}方向</summary>
                      <SavedEvidence job={job} quality={r.quality} />
                      <CompanyExit company={job.company} />
                    </details>
                  </div>
                )
              })}
              {limit < eligible.length && (
                <Button kind="text" onClick={() => setLimit(limit + 36)}>
                  继续查看剩余 {eligible.length - limit} 个
                </Button>
              )}
            </section>
          )}
        </>
      )}
      {edit && <Options close={() => setEdit(false)} />}
    </>
  )
}
