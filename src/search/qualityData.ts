// Only present the final state supplied by the backend. Legacy scores and screening
// labels never qualify a posting for the verified group.
export const states = {
  recommended: '已核实推荐',
  review: '待核实',
  incomplete: '待补信息',
  lead: '线索',
  off_direction: '方向偏离',
  ineligible: '资格不符',
  expired: '已失效',
  exited: '已退出',
  unknown: '旧记录待核',
}
export type Verdict = keyof typeof states
export type Evidence = {
  kind?: string
  label?: string
  field?: string
  status?: string
  quote?: string
  text?: string
  reason?: string
  fact?: string
  source?: string
  checkedAt?: string
  version?: string | number
  level?: string
  attachment?: number | null
  page?: number | null
  sheet?: number | string | null
  row?: number | null
  row_end?: number | null
  column?: number | string | null
}
export type Quality = {
  state?: string
  version?: number
  level?: string
  source?: string
  observedAt?: string
  reasons?: string[]
  preferred?: string[]
  questions?: string[]
  fields?: Record<string, string>
  evidence?: Evidence[]
  eligibility?: string
  qualification?: string
  complete?: boolean | null
  qualificationComplete?: boolean | null
  direction?: string
  availability?: string
  freshness?: string
  firstSeen?: string
  publishedAt?: string
  verifiedAt?: string
  deadline?: string
  profileVersion?: string | number
  sourceCount?: number
  needsRecheck?: boolean
  conflict?: boolean
  salary?: Partial<
    Record<
      'fixed' | 'reported' | 'range' | 'total' | 'commission' | 'bonus' | 'allowance' | 'currency',
      string | number
    >
  >
}
type CoverageCounts = Partial<
  Record<
    | 'entries'
    | 'companies'
    | 'verified'
    | 'withJobs'
    | 'suitable'
    | 'empty'
    | 'partial'
    | 'failed'
    | 'authRequired'
    | 'unverified'
    | 'paused',
    number | null
  >
>
export type Coverage = CoverageCounts & {
  scope?: 'registered' | 'daily'
  previousResults?: boolean
  attempt?: string
  pilot?: CoverageCounts & { tiers?: Record<string, CoverageCounts> }
  inventory?: {
    legacy?: number
    preset?: number
    candidate?: number
    registered?: number
    distinctEntries?: number
    candidateOnly?: number
  }
  platforms?: { channel: string }[]
}
export type QualityRow = { id: string; company: string; title: string; quality?: Quality }

export function verdict(q?: Quality): Verdict {
  return q?.state && Object.hasOwn(states, q.state) ? (q.state as Verdict) : 'unknown'
}

export function counts(rows: (Quality | undefined)[]) {
  const totals = new Map<Verdict, number>()
  for (const quality of rows) {
    const state = verdict(quality)
    totals.set(state, (totals.get(state) ?? 0) + 1)
  }
  return totals
}

// Preserve server order within a freshness band. Do not infer a new opening from
// its posting date, local import date, or a missing timestamp.
export function byFreshness<T extends { quality?: Quality }>(rows: T[]) {
  const fresh: T[] = [],
    changed: T[] = [],
    unknown: T[] = [],
    history: T[] = []
  for (const row of rows) {
    switch (row.quality?.freshness) {
      case 'new':
        fresh.push(row)
        break
      case 'changed':
        changed.push(row)
        break
      case 'history':
        history.push(row)
        break
      default:
        unknown.push(row)
    }
  }
  return { recent: [...fresh, ...changed, ...unknown], history }
}

export function employerGroups<T extends QualityRow>(rows: T[]) {
  const groups = new Map<string, T[]>()
  for (const row of rows) {
    if (verdict(row.quality) !== 'recommended' || !row.company.trim()) continue
    const group = groups.get(row.company)
    if (group) group.push(row)
    else groups.set(row.company, [row])
  }
  return Array.from(groups)
}

export const freshnessText: Record<string, string> = {
  new: '首次发现',
  changed: '有变更',
  history: '历史记录',
}
export function locationText(e: Evidence) {
  return [
    e.attachment === 0 ? '公告正文' : e.attachment ? '附件 ' + e.attachment : '',
    e.page && '第 ' + e.page + ' 页',
    e.sheet && '工作表 ' + e.sheet,
    e.row && '第 ' + e.row + (e.row_end && e.row_end > e.row ? '–' + e.row_end : '') + ' 行',
    e.column && '第 ' + e.column + ' 列',
  ]
    .filter(Boolean)
    .join(' · ')
}

export function numberText(value?: number | null) {
  return typeof value === 'number' && Number.isInteger(value) && value >= 0 ? String(value) : '待核'
}
