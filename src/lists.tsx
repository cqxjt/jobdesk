import { useState } from 'react'
import {
  ArrowDownToLine,
  CalendarClock,
  CheckCheck,
  ChevronRight,
  ClipboardCheck,
  ExternalLink,
  FilePlus2,
  MailPlus,
  MessageSquarePlus,
  Paperclip,
  Play,
  Plus,
  RefreshCw,
  Settings2,
  ShieldCheck,
  Search,
  SquareCheckBig,
  Upload,
} from 'lucide-react'
import {
  byRank,
  byTime,
  channel,
  coCount,
  dateOnly,
  employer,
  findJob,
  goJob,
  isApplied,
  isOpen,
  isPast,
  isQueue,
  jobName,
  localTime,
  relevant,
  stamp,
  status,
  tone,
  type Doc,
  type Job,
  type Page,
} from './data'
import {
  Badge,
  Button,
  Company,
  Empty,
  Field,
  FileLine,
  Heading,
  IconButton,
  JobsTable,
  More,
  Notice,
  Pills,
  SearchBox,
  Section,
  useDesk,
} from './shared'
type Task = {
  key: string
  due: string
  title: string
  sub: string
  label: string
  run: () => void
  skin: string
  order: number
}
export function Today() {
  const a = useDesk(),
    d = a.desk
  const now = new Date()
  const applied = d.jobs.filter(isApplied).sort((a, b) => b.confirmed.localeCompare(a.confirmed))
  const waiting = d.jobs.filter(isQueue).sort(byRank(d))
  const hold = d.jobs.filter((j) => !!j.pending)
  const ok = d.jobs.filter((j) => j.approved)
  const unseen = d.messages.filter((m) => !m.read).length
  const queue: Task[] = []
  d.messages
    .filter((m) => !m.done && (m.due || m.kind === 'reminder'))
    .forEach((m) => {
      const j = findJob(d, m.job)
      queue.push({
        key: m.id,
        due: m.due,
        title: m.title,
        sub: j ? jobName(j) : m.via,
        label: '查看要求',
        run: () => a.go({ tab: 'inbox', selected: m.id }),
        skin: /面试/.test(m.title) ? 'purple' : 'orange',
        order: m.due ? 0 : 1,
      })
    })
  d.jobs
    .filter(
      (j) =>
        !j.archived &&
        isOpen(j) &&
        j.deadline &&
        !j.check.hard.length &&
        (!isPast(j.deadline) || dateOnly(j.deadline) === dateOnly(localTime())),
    )
    .forEach((j) => {
      queue.push({
        key: j.id,
        due: j.deadline,
        title: '报名截止',
        sub: jobName(j),
        label: '看岗位',
        run: () => goJob(a, j),
        skin: 'orange',
        order: 0,
      })
    })
  if (hold.length)
    queue.push({
      key: 'hold',
      due: '',
      title: '核对 ' + hold.length + ' 个投递结果',
      sub: '接到回执后再计入已投递',
      label: '核对回执',
      run: () => a.go({ tab: 'applications', scope: 'pending' }),
      skin: 'orange',
      order: 1,
    })
  if (ok.length)
    queue.push({
      key: 'ok',
      due: '',
      title: '已审核 ' + ok.length + ' 份，等待最终确认',
      sub: '当前版本只在你确认后发起提交',
      label: '查看材料',
      run: () => a.go({ tab: 'review', scope: 'approved' }),
      skin: 'cyan',
      order: 2,
    })
  const proposals = d.proposals.filter((p) => !p.resolved)
  if (proposals.length)
    queue.push({
      key: 'changes',
      due: '',
      title: '有 ' + proposals.length + ' 条模型建议待查看',
      sub: '可逐条对照原稿',
      label: '查看建议',
      run: () => a.open({ kind: 'proposal', id: proposals[0].id }),
      skin: 'purple',
      order: 2,
    })
  if (waiting.length)
    queue.push({
      key: 'review',
      due: '',
      title: '审阅 ' + waiting.length + ' 份岗位材料',
      sub:
        waiting
          .slice(0, 3)
          .map((j) => employer(j.company))
          .join('、') + (waiting.length > 3 ? ' 等' : ''),
      label: '去审核',
      run: () => a.go({ tab: 'review' }),
      skin: 'blue',
      order: 3,
    })
  const [expand, setExpand] = useState(false)
  const tasks = queue.sort((a, b) => a.order - b.order || a.due.localeCompare(b.due))
  const unread = unseen ? unseen + ' 条未读消息' : '消息中心'
  const round = d.runs[0]
  return (
    <>
      <div className="page-header today-title">
        <div className="date-head">
          <h1>今天</h1>
          <span>
            {new Intl.DateTimeFormat('zh-CN', {
              month: 'long',
              day: 'numeric',
              weekday: 'long',
            })
              .format(now)
              .replace('日星', '日　星')}
          </span>
        </div>
        <div className="row">
          <Button icon={Search} onClick={() => a.go({ tab: 'search' })}>
            岗位搜索
          </Button>
          <Button icon={Plus} onClick={() => a.open({ kind: 'edit' })}>
            添加岗位
          </Button>
          <Button icon={Play} kind="primary" onClick={() => a.open({ kind: 'run' })}>
            运行筛选
          </Button>
        </div>
      </div>
      <LearningShelf />
      <Section title="待处理" num={tasks.length}>
        <More page={{ tab: 'inbox' }}>{unread}</More>
      </Section>
      <div className="agenda">
        {(expand ? tasks : tasks.slice(0, 4)).map((t, i) => (
          <div key={t.key} className={'task ' + t.skin}>
            <div className="due">
              {t.due ? (
                <>
                  <b>{stamp(t.due).slice(-5)}</b>
                  <small>
                    {isPast(t.due)
                      ? '已过时间'
                      : dateOnly(t.due) === dateOnly(localTime())
                        ? '今天'
                        : t.due.slice(5, 10)}
                  </small>
                </>
              ) : (
                <span>{t.skin === 'orange' ? '待核对' : '待安排'}</span>
              )}
            </div>
            <div className="line-dot">
              <i />
            </div>
            <div className="grow">
              <strong>{t.title}</strong>
              <small>{t.sub}</small>
            </div>
            <Button
              small
              kind={i === 0 ? 'primary' : t.skin === 'purple' ? 'lavender' : 'quiet'}
              onClick={t.run}
            >
              {t.label}
            </Button>
          </div>
        ))}
        {!tasks.length && (
          <Empty
            icon={CalendarClock}
            title={d.jobs.length ? '当前没有登记的待办' : '从一条岗位开始'}
            desc={
              d.jobs.length
                ? '可手工登记时间，也可以检查已连接的邮箱。'
                : '先录入公司和岗位要求，或在托管中心配置来源。'
            }
          >
            <Button
              small
              icon={d.jobs.length ? MessageSquarePlus : Plus}
              onClick={() => a.open(d.jobs.length ? { kind: 'note' } : { kind: 'edit' })}
            >
              {d.jobs.length ? '登记提醒' : '添加岗位'}
            </Button>
          </Empty>
        )}
      </div>
      {tasks.length > 4 && (
        <Button small kind="text" onClick={() => setExpand((x) => !x)}>
          {expand ? '收起' : '展开其余 ' + (tasks.length - 4) + ' 条待办'}
        </Button>
      )}
      <Section
        title={
          <>
            投递进度
            <small>
              累计 {applied.length} 个岗位 · {coCount(applied)} 家企业
            </small>
          </>
        }
      >
        <More page={{ tab: 'applications' }}>全部记录</More>
      </Section>
      {applied.length ? (
        <JobsTable rows={applied.slice(0, 5)} compact />
      ) : (
        <Empty title="还没有已核实的投递" desc="已审核材料和待核回执分开记录。" />
      )}
      <div className="today-meta">
        <div>
          <ShieldCheck size={16} />
          <span>
            {d.mode === 'review' ? '审核模式' : '手动模式'} ·{' '}
            {round ? '上次筛选 ' + stamp(round.at, true) : '尚未运行筛选'}
          </span>
        </div>
        <button onClick={() => a.go({ tab: 'manager', section: 'mail' })}>
          {d.has_mail && d.mailbox
            ? d.mail_ok
              ? '上次收件检查 ' + stamp(d.mail_ok, true)
              : '邮箱尚未检查'
            : '邮箱未连接'}
          <ChevronRight size={13} />
        </button>
      </div>
      <Section title="岗位准备">
        <More page={{ tab: 'jobs' }}>岗位库</More>
      </Section>
      <div className="overview">
        {(['AI 应用', '汽车', '海外'] as const).map((k) => {
          const js = d.jobs.filter((j) => isOpen(j) && j.direction === k && !j.check.hard.length)
          return (
            <button
              className="overview-cell card"
              key={k}
              onClick={() => a.go({ tab: 'jobs', category: k, scope: 'open' })}
            >
              <div>
                <strong>{k}</strong>
                <ChevronRight size={15} />
              </div>
              <p>
                <b>{js.length}</b> 个在看 · {js.filter((j) => j.doc).length} 份已备稿
              </p>
            </button>
          )
        })}
      </div>
    </>
  )
}
export function Jobs() {
  const a = useDesk(),
    { desk: d, page: p } = a
  const review = p.tab === 'review',
    applied = p.tab === 'applications'
  const set = (delta: Partial<Page>) => a.go({ ...p, ...delta }, true)
  const base = d.jobs
  const all = base.filter((j) => !j.archived)
  const approved = all.filter((j) => j.approved)
  const queue = all.filter(isQueue)
  const counts = base.filter(isApplied)
  const types: [string, string, Job[]][] = review
    ? [
        ['queue', '待审核', queue],
        ['qualified', '已核条件', queue.filter((j) => !j.blockers.length)],
        ['approved', '审核通过', approved],
        ['pending', '待核回执', all.filter((j) => !!j.pending)],
      ]
    : applied
      ? [
          ['submitted', '已投递', counts],
          ['pending', '待核回执', base.filter((j) => !!j.pending)],
          [
            'active',
            '跟进中',
            counts.filter((j) => !['已撤回', '已拒绝', '流程结束', '收到录用'].includes(j.stage)),
          ],
          [
            'closed',
            '已结束',
            counts.filter((j) => ['已撤回', '已拒绝', '流程结束', '收到录用'].includes(j.stage)),
          ],
        ]
      : [
          [
            'open',
            '在看',
            all.filter((j) => isOpen(j) && !j.check.hard.length && !isPast(j.deadline)),
          ],
          ['all', '全部', all],
          [
            'filtered',
            '已排除',
            all.filter((j) => isOpen(j) && (j.check.hard.length || isPast(j.deadline))),
          ],
          ['archive', '已归档', base.filter((j) => j.archived)],
        ]
  const [scope, , raw] = types.find(([k]) => k === p.scope) ?? types[0]
  const cats = Array.from(new Set(base.map((j) => j.direction).filter(Boolean)))
  const filtered = raw
    .filter(
      (j) =>
        (!p.selected || j.batch_run === p.selected) &&
        relevant(j, p.query || '') &&
        (!p.category || j.direction === p.category),
    )
    .sort(applied ? (x, y) => y.confirmed.localeCompare(x.confirmed) : byRank(d))
  const marked = queue.filter((j) => a.reviewed.has(j.sig))
  return (
    <>
      <Heading
        title={review ? '待我审核' : applied ? '投递记录' : '岗位库'}
        sub={
          review
            ? '打开岗位核对来源、资格和对应简历，审核通过后再决定是否投递。'
            : applied
              ? '已核实 ' +
                counts.length +
                ' 个岗位，涉及 ' +
                coCount(counts) +
                ' 家企业。相同岗位的多条凭据只计一次。'
              : '优先显示有企业招聘链接、符合城市和薪资偏好的岗位。历史岗位需重新核实。'
        }
      >
        {review ? (
          <Button
            kind="primary"
            icon={CheckCheck}
            disabled={!marked.length}
            onClick={() => a.open({ kind: 'batch' })}
          >
            审核已勾选的 {marked.length} 份
          </Button>
        ) : applied ? (
          <Button icon={MailPlus} onClick={() => a.open({ kind: 'note' })}>
            登记消息
          </Button>
        ) : (
          <>
            <Button icon={Search} onClick={() => a.go({ tab: 'search' })}>
              岗位搜索
            </Button>
            <Button kind="primary" icon={Plus} onClick={() => a.open({ kind: 'edit' })}>
              添加岗位
            </Button>
          </>
        )}
      </Heading>
      {p.selected && (
        <div className="review-bar">
          仅显示本轮新增线索
          <Button small kind="text" onClick={() => set({ selected: undefined })}>
            显示全部
          </Button>
        </div>
      )}
      {review && scope === 'queue' && (
        <div className="review-bar">
          <ClipboardCheck size={17} />
          <span>核实条件后，在“审核材料”查看实际版本并勾选。批量审核仅保存批准记录。</span>
        </div>
      )}
      <div className="filter-bar">
        <Pills
          items={types.map(([k, title, list]) => [k, title, list.length])}
          value={scope}
          change={(k) => set({ scope: k })}
        />
        <div className="row">
          <select
            aria-label="方向"
            value={p.category || ''}
            onChange={(e) => set({ category: e.currentTarget.value })}
          >
            <option value="">全部方向</option>
            {cats.map((c) => (
              <option key={c}>{c}</option>
            ))}
          </select>
          <SearchBox value={p.query || ''} onChange={(query) => set({ query })} />
        </div>
      </div>
      {raw.length || p.query || p.category ? (
        <JobsTable rows={filtered} applied={applied} marked={a.reviewed} />
      ) : (
        <Empty
          title={
            scope === 'pending'
              ? '没有需要核实的投递'
              : scope === 'approved'
                ? '还没有批准的材料'
                : '此分类没有岗位'
          }
          desc={scope === 'submitted' ? '请到岗位详情登记官网或邮箱回执。' : undefined}
        />
      )}
      {applied && (
        <p className="footnote">跟进记录来自已核对的消息和手工登记。邮箱送达无法证明招聘方已读。</p>
      )}
    </>
  )
}
export function Inbox() {
  const a = useDesk(),
    { page: p, desk: d } = a
  const canSync = !!d.mailbox && d.has_mail
  const all = d.messages.slice().sort((x, y) => Number(x.done) - Number(y.done) || byTime(x, y))
  const groups: [string, string, typeof all][] = [
    ['all', '全部', all],
    ['unread', '未读', all.filter((m) => !m.read)],
    ['todo', '待办', all.filter((m) => !m.done && (m.due || m.kind === 'reminder'))],
    ['receipt', '回执', all.filter((m) => m.kind === 'receipt')],
    ['other', '待关联', all.filter((m) => !m.job)],
  ]
  const [scope, , shown] = groups.find(([k]) => k === p.scope) ?? groups[0]
  const hits = shown.filter((m) =>
    (m.title + ' ' + m.body + ' ' + (findJob(d, m.job)?.company || ''))
      .toLowerCase()
      .includes((p.query || '').toLowerCase()),
  )
  const selected = hits.find((m) => m.id === p.selected) || hits[0]
  const job = findJob(d, selected?.job)
  async function sync() {
    if (!canSync) {
      a.go({ tab: 'manager', section: 'mail' })
      return
    }
    const r = await a.call('sync_mail')
    if (r) a.toast('本次新增 ' + r.count + ' 条相关邮件标题')
  }
  async function importMail() {
    const r = await a.call('import_eml')
    if (r) a.toast('新增 ' + r.count + ' 条邮件记录')
  }
  const act = (field: string, id?: string) => a.call('message', { id: selected.id, field, job: id })
  return (
    <>
      <Heading
        title="消息中心"
        sub={
          canSync
            ? d.mail_ok
              ? '上次检查 ' + stamp(d.mail_ok) + ' · ' + d.mail_status
              : '邮箱已配置，尚未成功检查'
            : '邮箱未连接 · 当前仅显示已导入和手工记录的消息'
        }
      >
        <Button icon={Upload} onClick={importMail}>
          导入 EML
        </Button>
        <Button icon={Plus} onClick={() => a.open({ kind: 'note' })}>
          登记消息
        </Button>
        <Button icon={canSync ? RefreshCw : Settings2} kind="primary" onClick={sync}>
          {canSync ? '检查收件箱' : '连接邮箱'}
        </Button>
      </Heading>
      <div className="filter-bar">
        <Pills
          items={groups.map(([k, label, ms]) => [k, label, ms.length])}
          value={scope}
          change={(v) => a.go({ ...p, scope: v, selected: '' }, true)}
        />
        <SearchBox
          hint="搜索消息或公司"
          value={p.query || ''}
          onChange={(v) => a.go({ ...p, query: v }, true)}
        />
      </div>
      {!selected ? (
        <Empty
          title="当前分类没有消息"
          desc={canSync ? '可检查收件箱或导入邮件文件。' : '可以先登记提醒或导入本地 EML 文件。'}
        />
      ) : (
        <div className="inbox card">
          <div className="message-list">
            {hits.map((m) => {
              const j = findJob(d, m.job)
              return (
                <button
                  className="message-item"
                  aria-current={selected.id === m.id ? 'true' : undefined}
                  key={m.id}
                  onClick={() => a.go({ ...p, selected: m.id }, true)}
                >
                  <div>
                    <b className="ellipsis">
                      {!m.read && <i />}
                      {j ? employer(j.company) : m.via}
                    </b>
                    <time>
                      {j?.date_only && m.kind === 'receipt'
                        ? dateOnly(m.at).slice(5)
                        : stamp(m.at, true)}
                    </time>
                  </div>
                  <div className="ellipsis">{m.title}</div>
                  <small className="ellipsis">
                    {m.done ? '已办结 · ' : ''}
                    {m.body || m.via}
                  </small>
                </button>
              )
            })}
          </div>
          <div className="letter" key={selected.id}>
            <div className="row space">
              <Badge
                color={
                  selected.done
                    ? 'grey'
                    : selected.kind === 'receipt'
                      ? 'cyan'
                      : tone(selected.title)
                }
              >
                {selected.done
                  ? '已办结'
                  : selected.kind === 'receipt'
                    ? '投递回执'
                    : selected.kind === 'progress'
                      ? '进度记录'
                      : selected.kind === 'reminder'
                        ? '待核对'
                        : selected.kind === 'note'
                          ? '手工登记'
                          : '待判断'}
              </Badge>
              <Button small kind="text" onClick={() => act('read')}>
                {selected.read ? '标为未读' : '标为已读'}
              </Button>
            </div>
            <h2>{selected.title}</h2>
            <small>
              {selected.via} ·{' '}
              {job?.date_only && selected.kind === 'receipt'
                ? dateOnly(selected.at)
                : stamp(selected.at)}
            </small>
            <p className="prose">
              {selected.body || '仅有邮件标题。请回到原邮箱核查内容和发件人。'}
            </p>
            {selected.due && (
              <Notice variant={selected.done ? 'info' : 'warn'}>
                提醒时间　{stamp(selected.due)}
              </Notice>
            )}
            {selected.kind !== 'receipt' && selected.kind !== 'progress' && (
              <Field label="关联岗位" help="关联消息不会修改投递状态">
                <select value={selected.job} onChange={(e) => act('bind', e.currentTarget.value)}>
                  <option value="">尚未关联</option>
                  {d.jobs.map((j) => (
                    <option value={j.id} key={j.id}>
                      {jobName(j)}
                    </option>
                  ))}
                </select>
              </Field>
            )}
            {job && (
              <button type="button" className="linked" onClick={() => goJob(a, job)}>
                <Company name={job.company} />
                <div className="grow">
                  <strong>{jobName(job)}</strong>
                  <small>
                    {status(job)} · {channel(job)}
                  </small>
                </div>
                <ChevronRight size={16} />
              </button>
            )}
            <div className="row wrap-row">
              {job && job.progress_url && (
                <Button
                  small
                  kind="primary"
                  icon={ExternalLink}
                  onClick={() => a.call('timeline', { id: job.id })}
                >
                  查看官网进度
                </Button>
              )}
              {job && (
                <Button small onClick={() => goJob(a, job, 'progress')}>
                  投递进度
                </Button>
              )}
              {job?.doc && (
                <Button small icon={Paperclip} onClick={() => goJob(a, job, 'resume')}>
                  对应简历
                </Button>
              )}
              {selected.kind !== 'receipt' && (
                <Button small icon={SquareCheckBig} onClick={() => act('done')}>
                  {selected.done ? '重新打开' : '标记办结'}
                </Button>
              )}
            </div>
          </div>
        </div>
      )}
    </>
  )
}

export function Library() {
  const a = useDesk(),
    { desk: d, page: p } = a
  const sent = new Set(d.jobs.map((j) => j.sent_doc).filter(Boolean))
  const sorted = d.files
    .slice()
    .sort((a, b) => b.added.localeCompare(a.added) || a.name.localeCompare(b.name, 'zh-CN'))
  const groups: [string, string, Doc[]][] = [
    ['all', '全部', sorted],
    ['sent', '已投版本', sorted.filter((f) => sent.has(f.id))],
    ['new', '工作台草稿', sorted.filter((f) => !!f.text)],
    ['original', '导入原件', sorted.filter((f) => !f.text)],
  ]
  const [scope, , list] = groups.find(([k]) => k === p.scope) ?? groups[0]
  const hits = list.filter(
    (f) =>
      (f.name + ' ' + f.label + ' ' + (findJob(d, f.job_id)?.company || ''))
        .toLowerCase()
        .includes((p.query || '').toLowerCase()) &&
      (!p.category || p.category === f.kind),
  )
  async function add() {
    const r = await a.call('import')
    if (r) a.toast('新增 ' + r.count + ' 份简历，内容相同的原件会合并')
  }
  return (
    <>
      <Heading title="简历库" sub="原件和每次修订分开保存。导出的文件不再受工作台加密保护。">
        <Button icon={Settings2} onClick={() => a.go({ tab: 'settings', section: 'profile' })}>
          个人资料
        </Button>
        <Button kind="primary" icon={FilePlus2} onClick={add}>
          导入简历
        </Button>
      </Heading>
      <div className="filter-bar">
        <Pills
          items={groups.map(([k, t, fs]) => [k, t, fs.length])}
          value={scope}
          change={(k) => a.go({ ...p, scope: k }, true)}
        />
        <div className="row">
          <select
            aria-label="格式"
            value={p.category || ''}
            onChange={(e) => a.go({ ...p, category: e.currentTarget.value }, true)}
          >
            <option value="">全部格式</option>
            <option value="pdf">PDF</option>
            <option value="docx">Word</option>
          </select>
          <SearchBox
            hint="搜索简历或公司"
            value={p.query || ''}
            onChange={(query) => a.go({ ...p, query }, true)}
          />
        </div>
      </div>
      {!hits.length ? (
        <Empty title="没有对应简历" desc="可导入 PDF 和 Word 文档。" />
      ) : (
        <div className="document-grid">
          {hits.map((f) => {
            const job = findJob(d, f.job_id) || d.jobs.find((j) => j.doc === f.id)
            return (
              <article className="doc-card card" key={f.id}>
                <button
                  className="open-file"
                  onClick={() => a.open({ kind: 'document', id: f.id })}
                >
                  <FileLine file={f} sub={sent.has(f.id) ? '已投版本 · 只读' : f.label} />
                </button>
                <div className="row space">
                  {job ? (
                    <More click={() => goJob(a, job)}>{employer(job.company)}</More>
                  ) : (
                    <small>未关联岗位</small>
                  )}
                  <div className="row">
                    <Button
                      small
                      kind="text"
                      onClick={() => a.open({ kind: 'document', id: f.id })}
                    >
                      预览
                    </Button>
                    <IconButton
                      title="导出未加密副本"
                      icon={ArrowDownToLine}
                      onClick={() => a.call('export', { id: f.id }, '已导出未加密副本')}
                    />
                  </div>
                </div>
              </article>
            )
          })}
        </div>
      )}
    </>
  )
}
import { LearningShelf } from './learning'
