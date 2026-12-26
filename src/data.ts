import { invoke } from '@tauri-apps/api/core'

export type Rules = {
  cities: string
  directions: string
  floor: number
  note: string
  blocked: string
  overseas: boolean
  year: number
  college: string
  major: string
  no_code: boolean
  no_experience: boolean
  english_support: boolean
}
export type Managed = {
  companies: string
  minimum: number
  limit: number
  days: number
}
export type Owner = {
  header: string
  education: string
  skills: string
  projects: string
  activity: string
  motivation: string
  facts: string
}
export type Provider = {
  id: string
  web_search: boolean
  has_key: boolean
  kind: 'codex' | 'compatible'
  name: string
  base: string
  model: string
  last: string
  status: string
}
export type Entry = {
  id: string
  job: string
  at: string
  via: string
  title: string
  body: string
  kind: string
  key: string
  read: boolean
  done: boolean
  due: string
}
export type Audit = {
  at: string
  what: string
  job: string
  detail: string
  hash: string
}
export type Feed = {
  id: string
  name: string
  url: string
  success: string
  last: string
  state: string
  active: boolean
}
export type Doc = {
  id: string
  name: string
  digest: string
  kind: 'docx' | 'pdf'
  size: number
  added: string
  label: string
  parent: string
  job_id: string
  text: string
}
export type BenchStatus = {
  schema: 1
  total: number
  local: number
  model: number
  batches: number
  done: number
  keep: number
  review: number
  reject: number
  missing: number
  intern: number
}
export type Round = {
  local: number
  id: string
  at: string
  read: number
  new: number
  rejected: number
  drafts: number
  ready: number
  duplicate: number
  errors: string[]
  text: string
}
export type Proposal = {
  id: string
  job: string
  at: string
  source: string
  basis: string
  job_version?: number | null
  original: string
  proposed: string
  comment: string
  resolved: boolean
}
export type Purpose = 'rewrite' | 'assess' | 'search' | 'research'
export type Prompt = {
  system: string
  user: string
  signature: string
  purpose: Purpose
  endpoint: string
}
export type Packet = {
  id: string
  job: string
  company: string
  title: string
  city: string
  doc: string
  hash: string
  when: string
  channel: string
  target: string
  subject: string
  body: string
  jd: string
}
export type JobInput = {
  company: string
  title: string
  city: string
  direction: string
  source: string
  progress_url: string
  channel: string
  recipient: string
  subject: string
  body: string
  salary: number
  pay: string
  jd: string
  notes: string
  batch: string
  deadline: string
  source_date: string
  source_kind: string
}
export type Job = JobInput & {
  risk?: { grade: string; [key: string]: unknown }
  id: string
  doc: string
  source_ok: boolean
  qualification_ok: boolean
  archived: boolean
  stage: string
  confirmed: string
  sent_doc: string
  sent_packet: string
  added: string
  edited: string
  origin: string
  check: { level: string; hard: string[]; watch: string[]; fit: string[] }
  approval: string
  approved_at: string
  pending: string
  pending_doc: string
  version: number
  filed_at: string
  batch_run: string
  follow_up: string
  date_only: boolean
  sig: string
  approved: boolean
  blockers: string[]
  projection: { route: string; reasons: string[] }
}
export type Desk = {
  scheduling: unknown
  learned: unknown
  learning: unknown
  lab: unknown
  locked: false
  task?: RemoteTask
  version: number
  revision: number
  mcp: {
    epoch: number
    available: boolean
    config: string
    clients: {
      id: string
      name: string
      access: 'pending' | 'read' | 'preferences' | 'write' | 'lab'
      at: string
      last: string
      calls: number
    }[]
  }
  mode: 'manual' | 'review'
  rules: Rules
  rule_history: [string, Rules][]
  owner: Owner
  jobs: Job[]
  files: Doc[]
  messages: Entry[]
  audit: Audit[]
  runs: Round[]
  provider: Provider
  providers: Provider[]
  search_profile: string
  feeds: Feed[]
  mailbox: string
  managed: Managed
  mail_ok: string
  mail_status: string
  proposals: Proposal[]
  packets: Packet[]
  imported: string
  has_mail: boolean
  has_key: boolean
  has_pin: boolean
  folder: string
  db_version: string
}
export type Snapshot = Desk | { locked: true }
export type RemoteTask = {
  id: string
  kind: 'test' | 'search' | 'rewrite' | 'assess' | 'feeds' | 'research'
  state: 'running' | 'done' | 'cancelled' | 'timeout' | 'failed'
  elapsed: number
  limit: number
  idle: number
  stage: string
  message: string
  result?: { proposal?: { id: string }; run?: Round; text?: string }
}
export type Result = {
  task?: RemoteTask
  id?: string
  cancelled?: boolean
  text?: string
  count?: number
  run?: Round
  files?: number
  jobs?: number
  doc?: string
  ids?: string[]
  proposal?: Proposal
}
export type Payload = Record<string, unknown>
export type Call = (op: string, fields?: Payload, success?: string) => Promise<Result | undefined>
export const rpc = async <T>(op: string, fields: Payload = {}) => {
  const request = invoke<T>('desk', { request: { ...fields, op } })
  // Bound only short local IPC. Never time out or replay a dispatch here.
  const polling = [
    'cancel_task',
    'task_status',
    'mcp_status',
    'bench_status',
    'module_status',
  ].includes(op)
  const starting = op === 'ask' || op === 'test_model' || (op === 'run' && fields.online === true)
  if (
    !polling &&
    !starting &&
    !['state', 'model_preview', 'lead_preview', 'handoff_prompt'].includes(op)
  )
    return request
  let timer: number | undefined
  try {
    return await Promise.race([
      request,
      new Promise<never>((_, reject) => {
        timer = window.setTimeout(
          () =>
            reject(
              starting
                ? '未收到启动确认，请先核对后台任务和运行记录，避免重复请求。'
                : '读取工作台状态超时，请重新核对。',
            ),
          polling ? 3500 : 8000,
        )
      }),
    ])
  } finally {
    window.clearTimeout(timer)
  }
}

export const tabs = {
  search: '岗位搜索',
  lab: '模型训练',
  today: '今日安排',
  inbox: '消息中心',
  jobs: '岗位库',
  review: '待我审核',
  applications: '投递记录',
  tracking: '进度追踪',
  docs: '简历库',
  manager: '托管中心',
  settings: '求职偏好',
  security: '数据安全',
} as const
export type Tab = keyof typeof tabs
export type Pane = 'summary' | 'progress' | 'resume' | 'review'
export type SearchList = 'daily' | 'results' | 'saved'
export type SearchView =
  | SearchList
  | 'plan'
  | 'sources'
  | 'companies'
  | 'packs'
  | 'discover'
  | 'feeds'
  | 'notices'
  | 'browser'
  | 'queue'
  | 'clock'
  | 'logs'
export type Page = {
  tab: Tab
  searchView?: SearchView
  returnList?: SearchList
  dailyFilters?: { group?: string; pay?: boolean; fresh?: boolean; limit?: number; quality?: string; history?: boolean }
  catalogFilters?: { source?: string; filter?: string; offset?: number; quality?: string; history?: boolean }
  savedQuality?: string
  companyQuery?: string
  job?: string
  pane?: Pane
  section?: string
  selected?: string
  scope?: string
  query?: string
  category?: string
}
export type Dialog =
  | { kind: 'edit'; id?: string }
  | { kind: 'note'; id?: string }
  | {
      kind: 'stage' | 'confirm' | 'unsent' | 'bind' | 'draft'
      id: string
      proposal?: string
      text?: string
    }
  | { kind: 'document'; id: string }
  | { kind: 'run' }
  | { kind: 'leads' }
  | { kind: 'proposal'; id: string }
  | { kind: 'prompt'; id?: string; purpose: Purpose; text?: string }
  | { kind: 'backup' | 'restore' | 'test_backup' }
  | { kind: 'pin' | 'batch' }
  | { kind: 'archive'; id: string }
  | { kind: 'removeFeed'; id: string }
export type AppState = {
  desk: Desk
  task: RemoteTask | null
  stopTask: () => void
  clearTask: () => void
  checking: boolean
  page: Page
  go: (p: Page, replace?: boolean) => void
  back: () => void
  busy: string
  open: (v: Dialog | null) => void
  call: Call
  toast: (s: string, error?: boolean) => void
  reviewed: Set<string>
  mark: (sig: string, on: boolean) => void
}
export function localTime(t = new Date()) {
  const pad = (n: number) => String(n).padStart(2, '0')
  return (
    String(t.getFullYear()) +
    '-' +
    pad(t.getMonth() + 1) +
    '-' +
    pad(t.getDate()) +
    ' ' +
    pad(t.getHours()) +
    ':' +
    pad(t.getMinutes())
  )
}
export const timeInput = (s?: string) => (s || '').replace(' ', 'T').slice(0, 16)
export const dateOnly = (s: string) => (s || '').slice(0, 10)
export function stamp(s?: string, short = false) {
  if (!s) return '未记录'
  const today = localTime().slice(0, 10)
  if (short && dateOnly(s) === today) return '今天 ' + s.slice(11, 16)
  return (short ? s.slice(5, 16) : s.slice(0, 16)).replace('T', ' ')
}
export const filed = (j: Job) => (j.date_only ? dateOnly(j.confirmed) : stamp(j.confirmed))
export const isPast = (time: string) => !!time && time.replace('T', ' ') < localTime()
export const bytes = (n: number) =>
  n >= 1048576 ? (n / 1048576).toFixed(1) + ' MB' : Math.max(1, Math.round(n / 1024)) + ' KB'
export const money = (n: number) => (n ? '¥' + n.toLocaleString('zh-CN') : '待核实')
export const channel = (j: Job) => (j.channel === 'mail' ? '邮件投递' : '官网网申')
export const jobName = (j: Job) => j.company + ' · ' + j.title
export function employer(code: string) {
  return code.replace(/^中国化学七化建$/, '七化建').replace('吉利汽车国际公司', '吉利国际')
}
export const webHost = (url: string) => {
  try {
    return new URL(url).hostname
  } catch {
    return ''
  }
}
export const modelName = (d: Desk) =>
  d.provider.kind === 'codex' ? 'Codex' : d.provider.name || d.provider.model
export const isOpen = (j: Job) => !j.pending && !j.confirmed && !j.archived
export const isQueue = (j: Job) => isOpen(j) && j.check.level === 'review' && !j.approved
export const isApplied = (j: Job) => !!j.confirmed
export function status(j: Job) {
  if (j.pending) return '待核回执'
  if (j.confirmed) return j.stage || '已投递'
  if (j.archived) return '已归档'
  if (j.check.hard.length) return '不符合'
  if (j.approved) return '已审核'
  if (isPast(j.deadline)) return '已截止'
  if (j.doc) return j.source_ok && j.qualification_ok ? '待审材料' : '待核岗位'
  return '待准备'
}
export const tone = (s: string) =>
  /面试|录用|演练/.test(s)
    ? 'purple'
    : /待核|测评|待办|待确认|过期|截止|待补/.test(s)
      ? 'orange'
      : /结束|已读|已拒|归档|已撤|排除|不符合|未连接/.test(s)
        ? 'grey'
        : /投递|筛选|已完成|办理/.test(s)
          ? 'cyan'
          : 'blue'
export const byTime = <T extends { at: string }>(a: T, b: T) => b.at.localeCompare(a.at)
export const relevant = (j: Job, q: string) =>
  [j.company, j.title, j.city, j.direction, j.notes, j.batch, j.jd]
    .join(' ')
    .toLowerCase()
    .includes(q.trim().toLowerCase())
export function rank(j: Job, d: Desk) {
  return (
    (j.source_kind === '企业岗位' ? 6 : 0) +
    (j.check.fit.includes('优先城市') ? 3 : 0) +
    (j.salary && j.salary >= d.rules.floor ? 4 : 0) +
    (j.source_ok ? 5 : 0) +
    (j.qualification_ok ? 3 : 0) +
    (j.deadline && !isPast(j.deadline) ? 2 : 0) +
    (d.files.some((f) => f.id === j.doc && f.kind === 'pdf') ? 2 : 0) -
    (j.check.hard.length || isPast(j.deadline) ? 100 : 0) -
    (j.check.watch.some((w) => w.includes('环保')) ? 4 : 0)
  )
}
export const byRank = (d: Desk) => (a: Job, b: Job) => rank(b, d) - rank(a, d)
export const eventsFor = (d: Desk, j: Job) => d.messages.filter((m) => m.job === j.id).sort(byTime)
export const docsFor = (d: Desk, j: Job) =>
  d.files.filter((f) => f.job_id === j.id || f.id === j.doc).reverse()
export function coCount(jobs: Job[]) {
  return new Set(jobs.map((j) => j.company.replace(/\s/g, ''))).size
}
export const goJob = (state: AppState, j: Job, pane: Pane = 'summary') =>
  state.go({ ...state.page, job: j.id, pane })
export const findJob = (s: Desk, id?: string) => s.jobs.find((j) => j.id === id)
export const findDoc = (s: Desk, id?: string) => s.files.find((f) => f.id === id)
export const stages = [
  '已投递',
  '筛选中',
  '测评中',
  '面试中',
  '收到录用',
  '已拒绝',
  '已撤回',
  '流程结束',
]
export function displaySource(j: Job) {
  if (!j.source) return '未补来源'
  if (j.source_ok || j.source_kind === '企业岗位' || j.source_kind === '公司官网') return '跳转官网'
  return j.source_kind === '高校公告' ? '查看公告' : '查看来源'
}
