import { useState } from 'react'
import { Badge, Button, Section, useDesk } from '../shared'
import {
  counts,
  employerGroups,
  freshnessText,
  locationText,
  numberText,
  states,
  verdict,
  type Coverage,
  type Quality,
  type QualityRow,
  type Verdict,
} from './qualityData'
import './quality.css'

const fieldNames: Record<string, string> = {
  title: '岗位',
  company: '用人单位',
  jd: '岗位原文',
  notes: '备注',
  city: '地点',
  responsibilities: '职责',
  duties: '职责',
  requirements: '资格要求',
  qualifications: '资格要求',
  common_requirements: '统一要求',
  major: '专业',
  education: '学历',
  degree: '学位',
  school: '院校',
  year: '届别',
  graduation: '毕业时间',
  experience: '经验',
  skills: '技能',
  skill: '技能',
  coding: '编程',
  programming: '编程',
  language: '语言',
  languages: '语言',
  salary: '薪资',
  pay: '薪酬原文',
  fixed: '固定底薪',
  range: '薪资区间',
  commission: '提成',
  bonus: '奖金',
  allowance: '补贴',
  batch: '招聘批次',
  deadline: '截止时间',
  source: '来源',
  source_date: '发布日期',
  publishedAt: '发布日期',
  availability: '在招状态',
  direction: '意向方向',
  external_id: '来源编号',
  code: '岗位编号',
  total: '总包',
  currency: '币种',
}
const statusNames: Record<string, string> = {
  extracted: '已提取',
  unrestricted: '明确不限',
  not_stated: '原文未写',
  read_failed: '读取失败',
  conflict: '多源冲突',
  hard: '硬性限制',
  watch: '待核',
  preferred: '优先项',
  fit: '匹配依据',
  direction: '方向',
  unknown: '待核',
  eligible: '符合',
  exclude: '不符',
  excluded: '排除',
  review: '待核',
  match: '匹配',
  related: '相关',
  low: '偏离',
  open: '在招',
  closed: '已关闭',
  expired: '已过期',
  missing: '疑似下架',
}
const label = (map: Record<string, string>, value?: string) =>
  value && typeof value === 'string' && Object.hasOwn(map, value) ? map[value] : ''
const status = (key?: string) => label(statusNames, key) || '待核'
const outcome = (key?: string) => (key === 'unknown' ? '未知' : label(statusNames, key) || '未知')
const completeness = (value?: boolean | null) =>
  value === true ? '完整' : value === false ? '不完整' : '未知'
const field = (key?: string) => label(fieldNames, key) || key || '原文'

export function QualityBadge({ quality }: { quality?: Quality }) {
  const key = verdict(quality)
  return (
    <Badge
      dot={false}
      color={
        key === 'recommended'
          ? 'cyan'
          : ['ineligible', 'incomplete', 'review'].includes(key)
            ? 'orange'
            : 'grey'
      }
    >
      {states[key]}
    </Badge>
  )
}

export function QualityFilter({
  values,
  value,
  change,
  scope,
  allActive = true,
}: {
  values: (Quality | undefined)[]
  value: string
  change: (state: string) => void
  scope: string
  allActive?: boolean
}) {
  const totals = counts(values)
  const keys = (Object.keys(states) as Verdict[]).filter(
    (key) => key === 'recommended' || key === value || totals.has(key),
  )
  return (
    <div className="sq-filters" role="group" aria-label={scope + '质量分类'}>
      <span>{scope}</span>
      <button type="button" aria-pressed={!value && allActive} onClick={() => change('')}>
        全部 <b>{values.length}</b>
      </button>
      {keys.map((key) => (
        <button
          key={key}
          type="button"
          aria-pressed={key === value}
          onClick={() => change(key === value ? '' : key)}
        >
          {states[key]} <b>{totals.get(key) ?? 0}</b>
        </button>
      ))}
    </div>
  )
}

export function CoverageSummary({ coverage, daily = false }: { coverage?: Coverage; daily?: boolean }) {
  const c = coverage
  const tiers = Object.entries(c?.pilot?.tiers || {})
  const inventory = c?.inventory
  return (
    <div className="sq-coverage" aria-label="企业覆盖">
      <b>
        {c?.scope === 'daily'
          ? '本轮'
          : c?.scope === 'registered'
            ? '登记库'
            : daily
              ? '本轮'
              : '登记库'}
        企业核验
      </b>
      {c && typeof c.companies === 'number' ? (
        <>
          <strong>
            {c.companies === 0
              ? '暂无企业样本'
              : numberText(c.verified) + ' / ' + numberText(c.companies) + ' 家'}
          </strong>
          {(
            [
              ['有岗', c.withJobs],
              ['明确无岗', c.empty],
              ['局部', c.partial],
              ['失败', c.failed],
              ['已暂停', c.paused],
              ['未核实', c.unverified],
              ['符合条件', c.suitable],
            ] as const
          ).map(([name, value]) => (
            <span key={name}>
              {name} <b>{numberText(value)}</b>
            </span>
          ))}
          <small>
            共 {numberText(c.entries)} 个入口 · 另有 {numberText(c.authRequired)} 个平台入口待授权
          </small>
          <details className="sq-review">
            <summary>核验范围与分层</summary>
            <p>分母包含未核实和失败的企业。所有选定入口完整读取才计入已核验，局部读取也可能有岗。</p>
            {inventory && (
              <p>
                来源清单独立入口 {numberText(inventory.distinctEntries)} · 每日原有{' '}
                {numberText(inventory.legacy)}
                {' · 预设 '}
                {numberText(inventory.preset)} · 登记 {numberText(inventory.registered)}
                {' · 候选 '}
                {numberText(inventory.candidate)} · 仅候选 {numberText(inventory.candidateOnly)}
                。清单有重叠，登记与候选均不代表已采集。
              </p>
            )}
            {!!c.platforms?.length && <p>待授权平台　{c.platforms.map((p) => p.channel).join('、')}</p>}
            {tiers.length > 0 && (
              <>
                <strong>抽样候选 · 企业属性与规模待核</strong>
                {tiers.map(([tier, v]) => (
                  <p key={tier}>
                    {tier}　核验 {numberText(v.verified)} / {numberText(v.companies)}
                    {' · 有岗 '}
                    {numberText(v.withJobs)} · 明确无岗 {numberText(v.empty)}
                    {' · 局部 '}
                    {numberText(v.partial)} · 失败 {numberText(v.failed)}
                    {' · 暂停 '}
                    {numberText(v.paused)} · 未核实 {numberText(v.unverified)}
                  </p>
                ))}
              </>
            )}
          </details>
        </>
      ) : (
        <span>缺少独立企业统计，入口数仅供核对。</span>
      )}
    </div>
  )
}

export function EvidenceList({
  fields,
  evidence = [],
  source,
}: Pick<Quality, 'fields' | 'evidence'> & { source?: string }) {
  return (
    <div className="sq-proof">
      {fields && (
        <div className="sq-fields">
          {Object.entries(fields).map(([k, v]) => (
            <span key={k} data-state={v}>
              {field(k)} · {status(v)}
            </span>
          ))}
        </div>
      )}
      {!!evidence?.length && (
        <details>
          <summary>逐条核对原文与出处 · {evidence.length} 条</summary>
          {evidence.map((e, i) => (
            <div key={i} className="sq-quote">
              <b>
                {[
                  ...new Set(
                    [e.kind || e.label, field(e.field), e.status && status(e.status)].filter(Boolean),
                  ),
                ].join(' · ')}
              </b>
              <span>{locationText(e)}</span>
              <blockquote>{e.quote || e.text || '未提供对应原句'}</blockquote>
              {e.fact && (
                <p>
                  {e.field === 'availability' ? '核实状态　' + status(e.fact) : '个人条件　' + e.fact}
                </p>
              )}
              {e.reason && <p>判断理由　{e.reason}</p>}
              <small>
                {[
                  e.source || source || '来源待核',
                  e.version && '版本 ' + e.version,
                  e.checkedAt ? '记录于 ' + e.checkedAt : '记录时间待核',
                ]
                  .filter(Boolean)
                  .join(' · ')}
              </small>
            </div>
          ))}
        </details>
      )}
    </div>
  )
}

type QualityDetailProps = {
  quality?: Quality
  source?: string
  firstSeen?: string
  published?: string
  deadline?: string
  fixed?: number
}
export function QualityDetail({
  quality: q,
  source,
  firstSeen,
  published,
  deadline,
  fixed,
}: QualityDetailProps) {
  const salary = q?.salary
  const base = salary?.fixed || (fixed && fixed > 0 ? fixed + ' 元' : '')
  return (
    <div className="sq-detail">
      <div className="sq-line">
        <QualityBadge quality={q} />
        <span>资料 · {completeness(q?.complete)}</span>
        <span>资格证据 · {completeness(q?.qualificationComplete)}</span>
        <span>资格 · {outcome(q?.eligibility || q?.qualification)}</span>
        <span>方向 · {status(q?.direction)}</span>
        <span>在招状态 · {outcome(q?.availability)}</span>
        {q?.needsRecheck && <strong>需要复核</strong>}
        {q?.conflict && <strong>原文冲突</strong>}
        {label(freshnessText, q?.freshness)}
      </div>
      {q?.reasons?.length ? (
        <b>{q.reasons.slice(0, 3).join(' · ')}</b>
      ) : (
        !q?.evidence?.length && <small>缺少可追溯的判断依据，请核对原文。</small>
      )}
      {q?.reasons && q.reasons.length > 3 && (
        <details className="sq-review">
          <summary>其他依据 · {q.reasons.length - 3} 条</summary>
          {q.reasons.slice(3).map((reason, i) => (
            <p key={i}>{reason}</p>
          ))}
        </details>
      )}
      {!!q?.questions?.length && <p className="sq-question">待核　{q.questions.join(' · ')}</p>}
      {!!q?.preferred?.length && <p>优先项　{q.preferred.join(' · ')}</p>}
      <div className="sq-line">
        <span>固定底薪 · {typeof base === 'number' ? base + ' 元' : base || '待核'}</span>
        {salary?.reported && <span>薪酬原文 · {salary.reported}</span>}
        {(['range', 'total', 'commission', 'bonus', 'allowance', 'currency'] as const).map((k) =>
          salary?.[k] ? (
            <span key={k}>
              {field(k)} · {salary[k]}
            </span>
          ) : null,
        )}
        {!base && <small>区间、提成及补贴不能证明固定底薪</small>}
      </div>
      <div className="sq-line">
        <span>发布　{q?.publishedAt || published || '待核'}</span>
        <span>首见　{q?.firstSeen || firstSeen || '未记录'}</span>
        <span>核实　{q?.verifiedAt || '未记录'}</span>
        <span>截止　{q?.deadline || deadline || '待核'}</span>
      </div>
      <small>
        {[
          source || q?.source,
          q?.version && '岗位版本 ' + q.version,
          q?.observedAt && '采集于 ' + q.observedAt,
          q?.profileVersion && '个人规则 ' + q.profileVersion,
          q?.sourceCount != null && numberText(q.sourceCount) + ' 个来源',
        ]
          .filter(Boolean)
          .join(' · ')}
      </small>
      <EvidenceList fields={q?.fields} evidence={q?.evidence} source={source || q?.source} />
    </div>
  )
}

export function EmployerGroups<T extends QualityRow>({
  rows,
  open,
  showEmpty = false,
}: {
  rows: T[]
  open: (job: T) => void
  showEmpty?: boolean
}) {
  const [expanded, expand] = useState(false)
  const groups = employerGroups(rows)
  if (!groups.length && !showEmpty) return null
  return (
    <section className="sq-employers">
      <Section title="企业推荐" num={groups.length}>
        <small>
          {groups.length
            ? '仅列已核实推荐，按同名企业分组'
            : '此范围暂无已核实推荐，可在下方核对线索和缺项。'}
        </small>
        {groups.length > 4 && (
          <Button small kind="text" onClick={() => expand(!expanded)}>
            {expanded ? '收起企业' : '查看全部 ' + groups.length + ' 家'}
          </Button>
        )}
      </Section>
      <div className="sq-grid">
        {(expanded ? groups : groups.slice(0, 4)).map(([name, jobs]) => (
          <div key={name} className="card">
            <b>{name}</b>
            <small>
              {jobs.length} 岗 · 首见 {jobs.filter((j) => j.quality?.freshness === 'new').length}
            </small>
            <Button kind="text" onClick={() => open(jobs[0])}>
              {jobs[0].title}
            </Button>
            <small>{jobs[0].quality?.reasons?.slice(0, 3).join(' · ')}</small>
            {jobs.length > 1 && (
              <details>
                <summary>同企业另有 {jobs.length - 1} 岗</summary>
                {jobs.slice(1).map((job) => (
                  <Button key={job.id} kind="text" onClick={() => open(job)}>
                    {job.title}
                  </Button>
                ))}
              </details>
            )}
          </div>
        ))}
      </div>
    </section>
  )
}

// Navigate to the existing lifecycle editor. Only its explicit save can exclude a company.
export function CompanyExit({ company }: { company: string }) {
  const a = useDesk()
  const current = a.page.searchView
  return (
    <Button
      kind="text"
      small
      onClick={() =>
        a.go({
          ...a.page,
          tab: 'search',
          searchView: 'companies',
          companyQuery: company,
          returnList: current === 'saved' || current === 'results' ? current : 'daily',
        })
      }
    >
      管理企业退出
    </Button>
  )
}
