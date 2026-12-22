import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react'
import {
  AlarmClock,
  CalendarCheck,
  Check,
  ChevronRight,
  ExternalLink,
  Inbox,
  MailCheck,
  RefreshCw,
  Upload,
} from 'lucide-react'
import {
  type Desk,
  type Job,
  type Entry,
  byTime,
  channel,
  coCount,
  dateOnly,
  employer,
  filed,
  goJob,
  jobName,
  localTime,
  relevant,
  rpc,
  stages,
  stamp,
  status,
  timeInput,
} from './data'
import {
  Badge,
  Button,
  CheckBox,
  Company,
  Empty,
  Field,
  Heading,
  Modal,
  Notice,
  Pills,
  SearchBox,
  useDesk,
} from './shared'
import './tracking.css'

type HistoryCursor = { account: string; validity: number; before: number }
type MailPage = { next: HistoryCursor | null; checked: number; count: number }
type Clock = {
  now: string
  minutes: number
  change: (minutes: number) => void
  sync: (older?: boolean, automated?: boolean) => Promise<void>
  checking: boolean
  history?: MailPage
  older: boolean
  next: string
  error: string
}
const ClockContext = createContext<Clock | null>(null)
const finished = (j: Job) => ['已拒绝', '已撤回', '流程结束'].includes(j.stage)
const follow = (m: Entry) => m.key.startsWith('track:follow:')
const isTracked = (j: Job) => !!(j.confirmed || j.pending)

// A runtime-only opt-in. Remounting the desk after a lock, restore or account
// change discards the timer. No persistent credential or timer in the WebView.
export function TrackingSession({ reload, children }: { reload: () => Promise<void>; children: ReactNode }) {
  const { desk: d, toast, busy, task } = useDesk()
  const [now, tick] = useState(localTime())
  const [minutes, setMinutes] = useState(0)
  const [next, schedule] = useState(0)
  const [checking, setChecking] = useState(false)
  const [older, setOlder] = useState(false)
  const [history, setHistory] = useState<MailPage>()
  const [error, fail] = useState('')
  const live = useRef(false)
  const pending = useRef(false)
  const prior = useRef(new Set<string>())
  const enabled = !!(d.mailbox && d.has_mail)
  useEffect(() => {
    live.current = true
    const id = window.setInterval(() => tick(localTime()), 15000)
    return () => {
      live.current = false
      window.clearInterval(id)
    }
  }, [])
  useEffect(() => {
    const due = d.messages.filter((m) => !m.done && m.due && m.due.slice(0, 16) <= now)
    const added = due.filter((m) => !prior.current.has(m.id))
    prior.current = new Set(due.map((m) => m.id))
    if (added.length) toast('有 ' + added.length + ' 项提醒已到时间，可在今日安排查看')
  }, [now, d.messages, toast])
  const change = useCallback((n: number) => {
    setMinutes(n)
    schedule(n ? Date.now() + n * 60000 : 0)
  }, [])
  useEffect(() => {
    if (!enabled) {
      change(0)
      setHistory(undefined)
    }
  }, [enabled, change])
  const sync = useCallback(
    async (older = false, automated = false) => {
      if (!live.current || !enabled || busy || pending.current) return
      if (older && (!history?.next || automated)) return
      pending.current = true
      setChecking(true)
      setOlder(older)
      fail('')
      let timer = 0
      try {
        // Use the read-only IMAP command, without making the rest of the desk inert.
        const result = await Promise.race([
          rpc<MailPage>('sync_mail', older ? { cursor: history?.next } : {}),
          new Promise<never>((_, reject) => {
            timer = window.setTimeout(
              () => reject('检查超时，本轮可能仍在结束，请稍后查看最近检查时间'),
              75000,
            )
          }),
        ])
        if (!live.current) return
        await reload()
        if (!live.current) return
        if (older) {
          setHistory(result)
          toast('补查较早 ' + result.checked + ' 封，新增 ' + result.count + ' 条招聘邮件标题')
        } else {
          // A scheduled check never advances or rewinds a manual history cursor.
          setHistory((previous) => (automated && previous ? previous : result))
          if (result.count || !automated) toast('本次检查新增 ' + result.count + ' 条招聘邮件标题')
          change(minutes)
        }
      } catch (e) {
        if (!live.current) return
        if (!older) change(0)
        fail((older ? '补查未完成 · ' : '') + (typeof e === 'string' ? e : '暂时无法检查邮箱，请核对连接。'))
        toast(older ? '本页补查未完成，未翻页。' : '收件检查未完成，定时检查已关闭。请到进度追踪查看。', true)
        await reload().catch(() => {})
      } finally {
        window.clearTimeout(timer)
        pending.current = false
        if (live.current) setChecking(false)
      }
    },
    [enabled, busy, minutes, reload, toast, change, history],
  )
  useEffect(() => {
    if (!next || !minutes || checking || busy || task?.state === 'running') return
    const check = () => {
      if (Date.now() >= next && !document.querySelector('dialog[open]')) void sync(false, true)
    }
    check()
    const timer = window.setInterval(check, 15000)
    return () => window.clearInterval(timer)
  }, [next, minutes, checking, busy, task?.state, sync])
  return (
    <ClockContext.Provider
      value={{
        now,
        minutes,
        change,
        sync,
        checking,
        older,
        history,
        next: next ? localTime(new Date(next)) : '',
        error,
      }}
    >
      {children}
    </ClockContext.Provider>
  )
}

function MailStatus() {
  const { desk: d, go } = useDesk(),
    clock = useContext(ClockContext)!
  const ready = !!(d.mailbox && d.has_mail)
  return (
    <section className="track-mail card" aria-label="收件检查">
      <div className="row wrap-row">
        <MailCheck size={19} />
        <div className="grow">
          <strong>
            {!ready
              ? '邮箱未连接'
              : clock.checking
                ? clock.older
                  ? '正在补查早期标题'
                  : '正在只读检查'
                : d.mail_ok
                  ? '上次成功 ' + stamp(d.mail_ok)
                  : '邮箱已配置，尚未检查成功'}
          </strong>
          <small>
            {!ready
              ? '可导入 EML 邮件或手工登记进度。官网状态需本人登录核实。'
              : clock.error || d.mail_status || '只读检查最近 100 封邮件的招聘相关标题，不读正文。'}
          </small>
        </div>
        {ready && (
          <select
            aria-label="本次解锁期间检查收件箱的频率"
            value={clock.minutes}
            disabled={clock.checking}
            onChange={(e) => clock.change(Number(e.currentTarget.value))}
          >
            <option value={0}>仅手动检查</option>
            {[15, 30, 60].map((n) => (
              <option key={n} value={n}>
                每 {n} 分钟检查
              </option>
            ))}
          </select>
        )}
        <Button
          small
          kind="soft"
          icon={ready ? RefreshCw : Inbox}
          disabled={clock.checking}
          onClick={() => (ready ? clock.sync() : go({ tab: 'manager', section: 'mail' }))}
        >
          {ready ? '检查收件箱' : '连接邮箱'}
        </Button>
      </div>
      {ready && (
        <small>
          {clock.next ? '预计下次 ' + stamp(clock.next, true) + ' · ' : ''}
          定时检查仅在本次解锁期间生效，失败即停。只读最近 100 封中的招聘相关标题，官网进度需自行核实。
        </small>
      )}
      {ready && (
        <div className="row wrap-row track-history">
          <small className="grow">
            {!clock.history
              ? '先检查收件箱，即可按需补查较早标题。'
              : clock.history.next
                ? '补查只向前读取一页，定时检查保留翻页位置。手动检查最新邮件会重置位置。'
                : '当前没有可继续补查的页。'}
          </small>
          {!!clock.history?.next && (
            <Button small kind="text" onClick={() => clock.sync(true)} disabled={clock.checking}>
              补查更早 100 封
            </Button>
          )}
        </div>
      )}
    </section>
  )
}

function norm(value: string) {
  return value.toLowerCase().replace(/[\s·（）()【】/—-]/gu, '')
}
function candidateJobs(mail: Entry, jobs: Job[]) {
  const text = norm(mail.title)
  return jobs
    .map((j) => {
      const company = [j.company, employer(j.company), j.company.replace(/(?:股份)?有限公司$/u, '')]
        .map(norm)
        .some((c) => c.length >= 2 && text.includes(c))
      const title = norm(j.title)
      const job = title.length >= 2 && text.includes(title)
      const weight = mail.job === j.id ? 10 : company ? (job ? 4 : 2) : job ? 1 : 0
      return { j, weight }
    })
    .sort((a, b) => b.weight - a.weight)
}
function hint(title: string) {
  if (
    /取消|抱歉|未通过|遗憾|婉拒|淘汰|拒绝|未录用|不通过|终止|不合适|撤回|拒信|reject|declin|cancel|unfortunately|not selected/i.test(
      title,
    )
  )
    return '结果或变更'
  if (/录用通知|录取通知|offer letter|录用意向/i.test(title)) return '录用'
  if (/面试|复试|初面|终面|interview/i.test(title)) return '面试'
  if (/测评|笔试|考试|assessment|online test/i.test(title)) return '测评'
  if (/已收|回执|申请成功|投递成功|received/i.test(title)) return '回执'
  return '招聘邮件'
}

function MailReview({ mail, close }: { mail: Entry; close: () => void }) {
  const a = useDesk()
  const options = useMemo(() => candidateJobs(mail, a.desk.jobs), [mail, a.desk.jobs])
  const top = options[0]
  const unique = top?.weight >= 2 && top.weight !== options[1]?.weight
  const [id, pick] = useState(mail.job || (unique ? top.j.id : ''))
  const [stage, setStage] = useState('')
  const [note, setNote] = useState('')
  const [due, setDue] = useState('')
  const [verified, check] = useState(false)
  const j = options.find((x) => x.j.id === id)?.j
  const canUpdate = !!(j?.confirmed && !finished(j))
  const previous = a.desk.messages.find((m) => m.job === id && m.kind === 'progress' && !m.done && m.due)
  const latest = a.desk.messages.filter((m) => m.job === id && m.kind === 'progress').sort(byTime)[0]
  const stale =
    !!j && (mail.at < j.confirmed || mail.at < (latest?.at || '') || mail.at.slice(0, 16) > localTime())
  const applied = a.desk.messages.some((m) => m.key === 'track:mail:' + mail.id)
  const accept =
    !!j &&
    verified &&
    !mail.done &&
    (!stage ||
      (canUpdate && !stale && !applied && note.trim().length >= 2 && (!due || due > timeInput(localTime()))))
  async function save() {
    if (!j || !accept) return
    if (
      await a.call(
        'track_mail',
        {
          id: mail.id,
          job: j.id,
          stage,
          verified,
          note,
          due: stage ? due : '',
          bound: mail.job,
          expected: j.stage,
        },
        stage ? '已按核对结果登记进度' : '邮件已关联，申请进度保持不变',
      )
    )
      close()
  }
  return (
    <Modal
      title="核对招聘邮件"
      sub={mail.via + ' · ' + stamp(mail.at)}
      close={close}
      footer={
        <>
          <Button onClick={close}>取消</Button>
          <Button kind="primary" disabled={!accept || !!a.busy} onClick={save}>
            {stage ? '确认更新进度' : '仅关联并办结'}
          </Button>
        </>
      }
    >
      <div className="stack">
        <div>
          <h3 className="wrap">{mail.title}</h3>
          <p className="prose track-body">{mail.body}</p>
        </div>
        <Field
          label="对应岗位"
          help={
            mail.job
              ? '此前已关联，可在消息中心核对关联。'
              : unique
                ? '暂按标题中的公司信息匹配，请核实具体岗位。'
                : '标题无法唯一匹配企业与岗位，请手动选择。'
          }
        >
          <select
            value={id}
            disabled={!!mail.job}
            onChange={(e) => {
              pick(e.currentTarget.value)
              setStage('')
              check(false)
              setNote('')
              setDue('')
            }}
          >
            <option value="">选择岗位</option>
            {options.map(({ j, weight }) => (
              <option value={j.id} key={j.id}>
                {weight > 1 && !mail.job ? '可能相关 · ' : ''}
                {jobName(j)} · {j.city || j.batch || '城市待核'} · {status(j)}
              </option>
            ))}
          </select>
        </Field>
        {j && (!canUpdate || stale || applied) ? (
          <Notice variant="warn">
            {!j.confirmed
              ? '本岗位没有已核实回执。关联邮件后，仍需单独核实投递凭证。'
              : stale
                ? '邮件时间与现有进度冲突，仅可关联原信。'
                : '已登记进度或流程结束，可保留原信。'}
          </Notice>
        ) : (
          j && (
            <Field label="如何处理" help="邮件分类仅供参考，核对原文后再选进度。">
              <select
                value={stage}
                onChange={(e) => {
                  setStage(e.currentTarget.value)
                  check(false)
                }}
              >
                <option value="">仅关联原信，不改变申请进度</option>
                {stages.slice(Math.max(1, stages.indexOf(j.stage))).map((s) => (
                  <option key={s} value={s}>
                    登记为{s}
                  </option>
                ))}
              </select>
            </Field>
          )
        )}
        {!!stage && (
          <>
            <Field label="核实依据">
              <input
                value={note}
                maxLength={1800}
                placeholder="例如，已核实二面时间和地点"
                onChange={(e) => {
                  setNote(e.currentTarget.value)
                  check(false)
                }}
              />
            </Field>
            <Field
              label="新日程提醒（可选）"
              help={
                previous
                  ? '本次更新会结束旧日程提醒 ' + stamp(previous.due) + '，需要保留请重填。'
                  : '请按邮箱原文中的时间核实后填写。'
              }
            >
              <input
                type="datetime-local"
                value={due}
                min={timeInput(localTime())}
                onChange={(e) => {
                  setDue(e.currentTarget.value)
                  check(false)
                }}
              />
            </Field>
          </>
        )}
        <CheckBox checked={verified} onChange={(e) => check(e.currentTarget.checked)}>
          我已核对原信、发件人和岗位，确认上述处理。
        </CheckBox>
      </div>
    </Modal>
  )
}

function nextMorning(days: number) {
  const when = new Date()
  when.setDate(when.getDate() + days)
  when.setHours(9, 0, 0, 0)
  return timeInput(localTime(when))
}
function FollowDialog({ job: j, previous, close }: { job: Job; previous?: Entry; close: () => void }) {
  const a = useDesk()
  const [due, setDue] = useState(previous ? timeInput(previous.due) : nextMorning(1))
  const [note, setNote] = useState(previous?.title || (j.pending ? '核实投递回执' : '查看招聘进度'))
  async function save() {
    if (
      await a.call(
        'track_follow',
        { id: j.id, note, due, previous: previous?.id || '' },
        '提醒已加入今日安排',
      )
    )
      close()
  }
  return (
    <Modal
      title={previous ? '调整跟进提醒' : '设置跟进提醒'}
      sub={jobName(j)}
      close={close}
      footer={
        <>
          <Button onClick={close}>取消</Button>
          <Button
            kind="primary"
            onClick={save}
            disabled={!!a.busy || note.trim().length < 2 || due <= timeInput(localTime())}
          >
            保存提醒
          </Button>
        </>
      }
    >
      <div className="stack">
        <Field label="提醒内容">
          <input value={note} maxLength={160} onChange={(e) => setNote(e.currentTarget.value)} />
        </Field>
        <Field label="提醒时间" help="保存在本机，打开工作台后查看。改期会保留旧记录，面试等日程单独计算。">
          <input
            type="datetime-local"
            min={timeInput(localTime())}
            value={due}
            onChange={(e) => setDue(e.currentTarget.value)}
          />
        </Field>
        <div className="row wrap-row">
          {[1, 3, 7].map((n) => (
            <Button key={n} small onClick={() => setDue(nextMorning(n))}>
              {n === 1 ? '明天上午 9 点' : n + ' 天后上午 9 点'}
            </Button>
          ))}
        </div>
      </div>
    </Modal>
  )
}
type Row = {
  j: Job
  last: string
  via: string
  todos: Entry[]
  next?: Entry
  active?: Entry
}
function collect(d: Desk): Row[] {
  const data = new Map<string, Row>()
  const packets = new Map(d.packets.map((p) => [p.id, p]))
  for (const j of d.jobs.filter(isTracked)) {
    const p = packets.get(j.pending)
    data.set(j.id, { j, last: j.confirmed || p?.when || j.edited, via: channel(j), todos: [] })
  }
  for (const m of d.messages) {
    const row = data.get(m.job)
    if (!row) continue
    if ((m.kind === 'progress' || m.kind === 'receipt') && m.at >= row.last) {
      row.last = m.at
      row.via = m.via
    }
    if (!m.done && m.due) {
      row.todos.push(m)
      if (follow(m)) row.active = m
    }
  }
  for (const row of data.values()) {
    row.todos.sort((a, b) => a.due.localeCompare(b.due))
    row.next = row.todos[0]
  }
  return [...data.values()].sort((a, b) => {
    const priority = (r: Row) => (r.next ? '0' + r.next.due : r.j.pending ? '1' : finished(r.j) ? '3' : '2')
    return priority(a).localeCompare(priority(b)) || a.last.localeCompare(b.last)
  })
}
function TrackRow({ row, edit }: { row: Row; edit: () => void }) {
  const { j, last, via, todos, active } = row
  const a = useDesk(),
    { now } = useContext(ClockContext)!
  const age = Math.floor((Date.parse(dateOnly(now)) - Date.parse(dateOnly(last))) / 86400000)
  const waiting =
    age >= 7 && !row.next && !finished(j) && !j.pending && ['已投递', '筛选中'].includes(j.stage)
  return (
    <article className="track-item">
      <div className="track-line">
        <button className="track-open" type="button" onClick={() => goJob(a, j, 'progress')}>
          <Company name={j.company} />
          <span className="grow">
            <strong className="ellipsis">{jobName(j)}</strong>
            <small>
              {j.city ? j.city + ' · ' : ''}
              {j.pending ? '发起于 ' + stamp(last) : '投递于 ' + filed(j)}
            </small>
          </span>
          <ChevronRight size={15} />
        </button>
        <Badge>{status(j)}</Badge>
        <div className="track-when">
          <span className="ellipsis">{via}</span>
          <small>
            {j.date_only && j.confirmed === last ? dateOnly(last) : stamp(last)}
            {waiting ? ' · ' + age + ' 天未更新' : ''}
          </small>
        </div>
        <div className="track-actions row wrap-row">
          {!!j.progress_url && (
            <Button small kind="text" icon={ExternalLink} onClick={() => a.call('timeline', { id: j.id })}>
              官网进度
            </Button>
          )}
          {!finished(j) && (
            <Button small icon={AlarmClock} onClick={edit}>
              {active ? '改期' : '跟进'}
            </Button>
          )}
          <Button
            small
            kind="soft"
            onClick={() => a.open({ kind: j.pending ? 'confirm' : 'stage', id: j.id })}
          >
            {j.pending ? '核实回执' : '更新进度'}
          </Button>
        </div>
      </div>
      {!!todos.length && (
        <div className="track-todos">
          {todos.map((m) => (
            <div key={m.id} className={'row' + (m.due.slice(0, 16) <= now ? ' is-due' : '')}>
              <CalendarCheck size={15} />
              <time>{stamp(m.due, true)}</time>
              <span className="grow wrap">{m.kind === 'progress' ? m.title + ' · ' + m.body : m.title}</span>
              <Button
                small
                kind="text"
                icon={Check}
                onClick={() => a.call('message', { id: m.id, field: 'done' }, '已办结这项提醒')}
              >
                办结
              </Button>
            </div>
          ))}
        </div>
      )}
    </article>
  )
}

export function TrackingCenter() {
  const a = useDesk(),
    { desk: d, page: p } = a
  const { now } = useContext(ClockContext)!
  const [selected, choose] = useState<{ id: string; kind: 'mail' | 'follow' }>()
  const [limit, show] = useState(30)
  const rows = useMemo(() => collect(d), [d])
  const mails = useMemo(
    () => d.messages.filter((m) => m.kind === 'mail' && !m.done).sort(byTime),
    [d.messages],
  )
  const confirmed = rows.filter((r) => r.j.confirmed)
  const pending = rows.filter((r) => r.j.pending)
  const actions = rows.filter((r) => r.next && dateOnly(r.next.due) <= dateOnly(now))
  const events = rows.filter((r) => r.j.confirmed && ['测评中', '面试中'].includes(r.j.stage))
  const groups: [string, string, Row[]][] = [
    ['all', '全部', rows],
    [
      'waiting',
      '等回复',
      confirmed.filter((r) => !finished(r.j) && !['测评中', '面试中', '收到录用'].includes(r.j.stage)),
    ],
    ['offer', '录用', confirmed.filter((r) => r.j.stage === '收到录用')],
    ['finished', '结束', confirmed.filter((r) => finished(r.j))],
  ]
  const tiles: [string, string, number, Row[]][] = [
    ['due', '今日及逾期', actions.length, actions],
    ['pending', '待核回执', pending.length, pending],
    ['events', '测评及面试', events.length, events],
    ['mail', '待核邮件', mails.length, []],
  ]
  const tile = tiles.find((x) => x[0] === p.scope)
  const visible = tile?.[3] || (groups.find((x) => x[0] === p.scope) || groups[0])[2]
  const q = p.query || ''
  const isMail = p.scope === 'mail'
  const found = visible.filter((r) => relevant(r.j, q))
  const letters = mails.filter((m) => m.title.toLowerCase().includes(q.trim().toLowerCase()))
  const filtered = isMail ? letters.length : found.length
  const set = (scope: string, query = '') => {
    show(30)
    a.go({ ...p, scope, query }, true)
  }
  const current = selected?.kind === 'follow' ? rows.find((r) => r.j.id === selected.id) : undefined
  const mail = selected?.kind === 'mail' ? mails.find((m) => m.id === selected.id) : undefined
  async function importMail() {
    const r = await a.call('import_eml')
    if (r) {
      a.toast('新增 ' + r.count + ' 封邮件。同一封的正文会补入已有标题。')
      set('mail')
    }
  }
  return (
    <div className="tracking-center">
      <Heading
        title="进度追踪"
        sub={
          '已核实 ' +
          confirmed.length +
          ' 个岗位 · ' +
          coCount(confirmed.map((r) => r.j)) +
          ' 家企业。待核回执单列，来信需本人确认。'
        }
      >
        <Button icon={Upload} onClick={importMail}>
          导入 EML
        </Button>
        <Button icon={Inbox} onClick={() => a.go({ tab: 'inbox' })}>
          消息中心
        </Button>
      </Heading>
      <div className="track-tiles" role="group" aria-label="待跟进分类">
        {tiles.map(([key, title, n]) => (
          <button
            key={key}
            type="button"
            aria-pressed={p.scope === key}
            onClick={() => set(p.scope === key ? 'all' : key)}
          >
            <span>{title}</span>
            <strong>{n}</strong>
          </button>
        ))}
      </div>
      <MailStatus />
      <div className="filter-bar">
        <Pills
          items={[
            ...groups.map(([k, label, list]): [string, string, number] => [k, label, list.length]),
            ...(tile ? [[tile[0], tile[1], tile[2]] as [string, string, number]] : []),
          ]}
          label="申请状态"
          value={p.scope || 'all'}
          change={(k) => set(k)}
        />
        <SearchBox
          hint={isMail ? '搜索邮件标题' : '搜索公司、岗位或城市'}
          value={q}
          onChange={(v) => set(p.scope || 'all', v)}
        />
      </div>
      {!filtered ? (
        <Empty
          title={
            q
              ? '没有匹配结果'
              : isMail
                ? '没有待核对的已导入邮件'
                : p.scope && p.scope !== 'all'
                  ? '这个分类暂无记录'
                  : '暂无投递记录'
          }
          desc={isMail ? '仅显示工作台已导入且尚未办结的邮件。' : '完成投递后，在对应岗位的进度页核实回执。'}
        >
          <Button
            small
            onClick={() => (q || (p.scope && p.scope !== 'all') ? set('all') : a.go({ tab: 'jobs' }))}
          >
            {q || (p.scope && p.scope !== 'all') ? '查看全部' : '前往岗位库'}
          </Button>
        </Empty>
      ) : (
        <div className="card track-table">
          {isMail
            ? letters.slice(0, limit).map((m) => (
                <button
                  type="button"
                  key={m.id}
                  className="track-email"
                  onClick={() => choose({ kind: 'mail', id: m.id })}
                >
                  <Badge>{hint(m.title)}</Badge>
                  <span className="grow">
                    <strong className="ellipsis">{m.title}</strong>
                    <small>
                      {m.via} · {stamp(m.at)} {m.job ? ' · 已关联岗位' : ''}
                    </small>
                  </span>
                  <span>核对邮件</span>
                  <ChevronRight size={15} />
                </button>
              ))
            : found
                .slice(0, limit)
                .map((row) => (
                  <TrackRow key={row.j.id} row={row} edit={() => choose({ kind: 'follow', id: row.j.id })} />
                ))}
          {filtered > limit && (
            <Button kind="text" onClick={() => show(limit + 30)}>
              继续显示余下 {filtered - limit} 项
            </Button>
          )}
        </div>
      )}
      {current && <FollowDialog job={current.j} previous={current.active} close={() => choose(undefined)} />}
      {mail && <MailReview mail={mail} close={() => choose(undefined)} />}
    </div>
  )
}
