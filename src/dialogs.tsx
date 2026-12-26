import { useEffect, useState, type ReactNode } from 'react'
import { ArrowDownToLine, ArrowRight, Check, FileText, Play, Save, Send } from 'lucide-react'
import {
  channel,
  findDoc,
  findJob,
  isOpen,
  isQueue,
  jobName,
  localTime,
  rpc,
  stages,
  stamp,
  timeInput,
  type Dialog,
  type Job,
  type JobInput,
  type Prompt,
  type Proposal,
  type Purpose,
  type Round,
} from './data'
import {
  Button,
  CheckBox,
  Empty,
  Field,
  FileLine,
  Modal,
  More,
  Notice,
  SearchBox,
  Spinner,
  useDesk,
} from './shared'
import { Preview } from './preview'
import { RoundSummary } from './settings'
import { WaitForTask } from './tasks'
import { LeadTransfer, ModelChoice, RunModes } from './model-picker'

function Footer({
  children,
  back,
  close = '取消',
}: {
  children?: ReactNode
  back?: () => void
  close?: string
}) {
  const a = useDesk()
  return (
    <>
      <Button disabled={!!a.busy} onClick={() => (back ? back() : a.open(null))}>
        {close}
      </Button>
      {children}
    </>
  )
}
function Editor({ j }: { j?: Job }) {
  const a = useDesk()
  const [v, set] = useState<JobInput>(
    j || {
      company: '',
      title: '',
      city: '',
      direction: '',
      source: '',
      progress_url: '',
      channel: 'web',
      recipient: '',
      subject: '',
      body: '',
      salary: 0,
      pay: '',
      jd: '',
      notes: '',
      batch: '',
      deadline: '',
      source_date: localTime().slice(0, 10),
      source_kind: '待核实',
    },
  )
  const change = (k: keyof JobInput, t: string | number) => set({ ...v, [k]: t })
  const field = (k: Exclude<keyof JobInput, 'salary'>, title: string, hint = '', wide = false) => (
    <Field wide={wide} label={title}>
      <input value={v[k]} placeholder={hint} onChange={(e) => change(k, e.target.value)} />
    </Field>
  )
  const area = (k: 'jd' | 'notes' | 'body', title: string, n: number, hint = '') => (
    <Field label={title} wide>
      <textarea
        rows={n}
        value={v[k]}
        maxLength={18000}
        placeholder={hint}
        onChange={(e) => change(k, e.target.value)}
      />
    </Field>
  )
  async function submit() {
    const job = {
      ...v,
      company: v.company.trim(),
      title: v.title.trim(),
      recipient: v.recipient.trim(),
      source: v.source.trim(),
      progress_url: v.progress_url.trim(),
    }
    if (job.channel === 'web') {
      job.body = ''
      job.subject = ''
      job.recipient = ''
    }
    const r = await a.call(
      j ? 'edit' : 'create',
      { job },
      j ? '已保存，需重新核实资格并审核版本' : '已添加到岗位库',
    )
    if (r) {
      if (!j && r.id) a.go({ tab: 'jobs', job: r.id, pane: 'summary' })
      else a.open(null)
    }
  }
  return (
    <Modal
      title={j ? '编辑岗位和渠道' : '添加岗位'}
      sub={
        j
          ? '保存后原核实结果和批准记录将失效，已绑定的简历仍会保留。'
          : '先填公司和岗位即可留存，提交前再核实官方来源。'
      }
      wide
      footer={
        <Footer>
          <Button
            kind="primary"
            icon={Save}
            disabled={!!a.busy || !v.company.trim() || !v.title.trim()}
            onClick={submit}
          >
            保存岗位
          </Button>
        </Footer>
      }
    >
      <div className="form-grid">
        {field('company', '公司名称 *')}
        {field('title', '岗位名称 *')}
        {field('city', '工作城市', '如重庆、深圳')}
        <Field label="方向">
          <select value={v.direction} onChange={(e) => change('direction', e.target.value)}>
            <option value="">运行筛选时识别</option>
            {Array.from(
              new Set(['AI 应用', '汽车', '海外', '机器人', '其他', v.direction].filter(Boolean)),
            ).map((t) => (
              <option key={t}>{t}</option>
            ))}
          </select>
        </Field>
        {field('batch', '批次或岗位编号', '如秋招 A123')}
        <Field label="报名截止（可留空）">
          <input
            type="datetime-local"
            value={timeInput(v.deadline)}
            onChange={(e) => change('deadline', e.target.value)}
          />
        </Field>
        <Field label="固定月薪下限（元）" help="只填已证实的固定部分，不确定留空。">
          <input
            type="number"
            min={0}
            max={1000000}
            value={v.salary || ''}
            onChange={(e) => change('salary', Number(e.target.value))}
          />
        </Field>
        {field('pay', '薪资说明', '综合、绩效、津贴分别注明')}
        {area('jd', '岗位职责和任职要求', 5, '粘贴岗位原文，保留学历、专业、应届年份、经验、外语和编程要求')}
        {area('notes', '核对记录与个人判断', 3, '招聘人数、学校偏好依据、待确认的问题')}
        <div className="wide">
          <h3>渠道和来源</h3>
        </div>
        <Field label="投递方式">
          <select value={v.channel} onChange={(e) => change('channel', e.target.value)}>
            <option value="web">官网网申</option>
            <option value="mail">招聘邮箱</option>
          </select>
        </Field>
        <Field label="来源类型">
          <select value={v.source_kind || '待核实'} onChange={(e) => change('source_kind', e.target.value)}>
            {['企业岗位', '公司官网', '高校公告', '招聘平台', '待核实'].map((k) => (
              <option key={k}>{k}</option>
            ))}
          </select>
        </Field>
        {field(
          'source',
          v.channel === 'web' ? '岗位原链接或官网申请地址' : '公布收件邮箱的官方链接',
          'https://',
          true,
        )}
        {field('progress_url', '官网进度查询地址（可选）', 'https://')}
        {field('source_date', '来源日期', '年-月-日')}
        {v.channel === 'mail' && (
          <>
            {field('recipient', '唯一收件邮箱')}
            {field('subject', '邮件主题')}
            {area('body', '邮件正文', 6)}
            <Notice>附件在岗位简历中选择。这里保存的正文不会自动发送。</Notice>
          </>
        )}
      </div>
    </Modal>
  )
}
function Note({ j }: { j?: Job }) {
  const a = useDesk()
  const [entry, write] = useState({
    title: '',
    body: '',
    due: '',
    at: timeInput(localTime()),
    job: j?.id || '',
  })
  async function submit() {
    if (await a.call('note', { entry }, '已添加到消息中心')) a.open(null)
  }
  return (
    <Modal
      title="登记消息与提醒"
      sub="提醒保存在工作台内，到期时可在今日安排查看。"
      footer={
        <Footer>
          <Button kind="primary" icon={Save} disabled={!entry.title.trim() || !!a.busy} onClick={submit}>
            保存
          </Button>
        </Footer>
      }
    >
      <div className="stack">
        <Field label="关联岗位">
          <select value={entry.job} onChange={(e) => write({ ...entry, job: e.target.value })}>
            <option value="">暂不关联</option>
            {a.desk.jobs.map((j) => (
              <option value={j.id} key={j.id}>
                {jobName(j)}
              </option>
            ))}
          </select>
        </Field>
        <Field label="标题">
          <input
            value={entry.title}
            maxLength={300}
            onChange={(e) => write({ ...entry, title: e.target.value })}
            placeholder="如 面试通知、测评截止"
          />
        </Field>
        <Field label="正文">
          <textarea rows={5} value={entry.body} onChange={(e) => write({ ...entry, body: e.target.value })} />
        </Field>
        <div className="two-fields">
          <Field label="记录时间">
            <input
              type="datetime-local"
              value={entry.at}
              onChange={(e) => write({ ...entry, at: e.target.value })}
            />
          </Field>
          <Field label="提醒时间（可选）">
            <input
              type="datetime-local"
              value={entry.due}
              onChange={(e) => write({ ...entry, due: e.target.value })}
            />
          </Field>
        </div>
      </div>
    </Modal>
  )
}
function Stage({ j, kind }: { j: Job; kind: 'stage' | 'confirm' | 'unsent' }) {
  const a = useDesk()
  const [stage, update] = useState(j.stage || '已投递')
  const [via, method] = useState(j.channel === 'mail' ? '邮件送达通知' : '官网申请记录')
  const [note, noteSet] = useState('')
  const [due, when] = useState('')
  const [at, setAt] = useState(timeInput(localTime()))
  const [checked, agree] = useState(false)
  const confirm = kind === 'confirm',
    unsent = kind === 'unsent'
  // Keep the attempt the user opened, even if the desk refreshes underneath the form.
  const [packet] = useState(j.pending)
  const staleAttempt = unsent && (!packet || packet !== j.pending)
  const f = findDoc(a.desk, j.sent_doc || j.pending_doc || j.doc)
  async function submit() {
    const r = await a.call(
      kind,
      unsent ? { id: j.id, packet, note } : { id: j.id, stage, via, note, due, proof: note, at },
      confirm
        ? '已登记凭据，同一岗位只计一次'
        : unsent
          ? '已解除本次待核状态，提交前需重新审核'
          : '已更新进度',
    )
    if (r) a.open(null)
  }
  const title = confirm ? '登记已投凭据' : unsent ? '核实未投出' : '更新投递进度'
  return (
    <Modal
      title={title}
      sub={jobName(j)}
      footer={
        <Footer>
          <Button
            kind="primary"
            icon={Check}
            disabled={
              !!a.busy ||
              staleAttempt ||
              note.trim().length < (kind === 'stage' ? 2 : 4) ||
              (kind !== 'stage' && !checked) ||
              (confirm && !at)
            }
            onClick={submit}
          >
            {title}
          </Button>
        </Footer>
      }
    >
      <div className="stack">
        {confirm ? (
          <>
            <Notice variant="warn">
              请以官网成功记录或邮箱送达凭据为准。打开网页或收到系统提示无法证明已经投递。登记后会锁定本次投递材料。
            </Notice>
            {f ? <FileLine file={f} /> : <small>尚未关联当时的简历，核实后将以缺少附件的形式留档。</small>}
            <Field label="凭据来源">
              <select value={via} onChange={(e) => method(e.target.value)}>
                {['官网申请记录', '邮件送达通知', '招聘方明确确认', '招聘平台投递记录'].map((x) => (
                  <option key={x}>{x}</option>
                ))}
              </select>
            </Field>
            <Field label="投递或回执时间">
              <input
                type="datetime-local"
                max={timeInput(localTime())}
                value={at}
                onChange={(e) => setAt(e.target.value)}
              />
            </Field>
          </>
        ) : unsent ? (
          <Notice variant="warn">
            {staleAttempt
              ? '待核实的提交已变更，请刷新后重新打开本次投递。'
              : '仅在确认企业没有收到申请后解除。若结果仍不明，请先查官网记录或发件箱，防止重复发送。'}
          </Notice>
        ) : (
          <>
            <Field label="当前进度">
              <select value={stage} onChange={(e) => update(e.target.value)}>
                {stages.map((x) => (
                  <option key={x}>{x}</option>
                ))}
              </select>
            </Field>
            <Field label="下一次提醒（可选）" help="更新会办结上次进度提醒，手工登记的独立提醒会保留。">
              <input type="datetime-local" value={due} onChange={(e) => when(e.target.value)} />
            </Field>
          </>
        )}
        <Field label={confirm ? '回执原文摘要或申请编号' : unsent ? '核实依据' : '进度依据与说明'}>
          <textarea
            rows={4}
            value={note}
            onChange={(e) => noteSet(e.target.value)}
            placeholder="只填写已经核实的内容，勿填写密码或验证码"
          />
        </Field>
        {kind !== 'stage' && (
          <CheckBox checked={checked} onChange={(e) => agree(e.target.checked)}>
            {unsent ? '已确认本次没有投出' : '已核实岗位、材料及成功凭据'}
          </CheckBox>
        )}
      </div>
    </Modal>
  )
}
function Bind({ j }: { j: Job }) {
  const a = useDesk()
  const [query, set] = useState('')
  const [id, pick] = useState(j.doc)
  const files = a.desk.files
    .filter((f) => f.name.toLowerCase().includes(query.toLowerCase()))
    .sort((x, y) => Number(y.job_id === j.id) - Number(x.job_id === j.id) || y.added.localeCompare(x.added))
  async function choose() {
    if (await a.call('bind', { id: j.id, doc: id }, '已选择此版本，原件仍保留')) a.open(null)
  }
  return (
    <Modal
      title="选择简历版本"
      sub={jobName(j)}
      footer={
        <Footer>
          <Button kind="primary" disabled={!id || id === j.doc || !!a.busy} onClick={choose}>
            绑定所选简历
          </Button>
        </Footer>
      }
    >
      <div className="stack">
        <SearchBox value={query} onChange={set} hint="搜索简历名称" />
        <div className="select-files">
          {files.map((f) => (
            <button className={id === f.id ? 'selected' : ''} key={f.id} onClick={() => pick(f.id)}>
              <FileLine file={f} extra={id === f.id ? <Check size={16} /> : null} />
            </button>
          ))}
        </div>
        {!files.length && <Empty title="没有找到对应简历" />}
      </div>
    </Modal>
  )
}
function RunNow() {
  const a = useDesk(),
    d = a.desk
  const [online, connect] = useState(false)
  const [local, setLocal] = useState(true)
  const [round, show] = useState<Round>()
  const n = d.feeds.filter((f) => f.active).length
  const [ticket, track] = useState('')
  const [message, report] = useState('')
  const current = a.task?.id === ticket ? a.task : null
  const occupied = a.task?.state === 'running'
  useEffect(() => {
    if (!current || current.state === 'running') return
    if (current.result?.run) show(current.result.run)
    else {
      report(current.message)
      connect(false)
    }
    track('')
    a.clearTask()
  }, [current])
  const ready = d.mode === 'review' && !!d.owner.header.trim()
  async function run() {
    report('')
    const v = await a.call('run', { online, local })
    if (v?.task) track(v.task.id)
    if (v?.run) show(v.run)
  }
  if (current?.state === 'running') return <WaitForTask task={current} />
  return (
    <Modal
      title={round ? '本轮结果' : '运行筛选'}
      sub={d.mode === 'review' ? '当前为审核模式' : '当前为手动模式'}
      footer={
        round ? (
          <Footer close="关闭">
            <Button kind="primary" onClick={() => a.go({ tab: round.ready ? 'review' : 'jobs' })}>
              {round.ready ? '去审核' : '查看岗位'}
            </Button>
          </Footer>
        ) : (
          <Footer>
            <Button icon={Play} kind="primary" disabled={!!a.busy || (occupied && online)} onClick={run}>
              {a.busy ? '正在筛选' : online ? '读取来源并筛选' : '在本机运行'}
            </Button>
          </Footer>
        )
      }
    >
      {round ? (
        <RoundSummary run={round} />
      ) : (
        <div className="stack">
          <RunModes value="run" />
          {message && <Notice variant="warn">{message}</Notice>}
          {occupied && <Notice>后台任务正在运行，你仍可在本机筛选已有岗位。</Notice>}
          <p>按当前偏好复核本机 {d.jobs.length} 个岗位，保留历史记录，识别重复项和硬性条件。</p>
          {ready ? (
            <p>
              对符合初筛、有明确方向但还没简历的岗位，按已有个人资料生成最多 12 份 Word
              初稿。所有新稿等你查看。
            </p>
          ) : (
            <p>{d.mode === 'manual' ? '手动模式不生成初稿。' : '个人资料未填写，暂不自动起草。'}</p>
          )}
          <CheckBox checked={local} disabled={!!a.busy} onChange={(e) => setLocal(e.target.checked)}>
            导入本机岗位线索文件，跳过已处理的内容
          </CheckBox>
          {n ? (
            <CheckBox
              checked={online}
              disabled={!!a.busy || occupied}
              onChange={(e) => connect(e.target.checked)}
            >
              同时联网读取 {n} 个已启用的公开岗位源
            </CheckBox>
          ) : (
            <div>
              <small>当前没有启用的公开职位源，本轮不访问招聘网站。</small>
              <More page={{ tab: 'search', searchView: 'feeds' }}>设置订阅来源</More>
            </div>
          )}
          <Notice>本机筛选不调用模型。想让模型查找新岗位，请选上方的“模型检索”。</Notice>
        </div>
      )}
    </Modal>
  )
}
function Backup({ kind }: { kind: 'backup' | 'restore' | 'test_backup' }) {
  const a = useDesk()
  const save = kind === 'backup'
  const [password, set] = useState(''),
    [again, repeat] = useState('')
  const [out, result] = useState('')
  const label = save ? '导出加密备份' : kind === 'restore' ? '恢复本机资料' : '验证备份'
  async function run() {
    const r = await a.call(kind, { password })
    if (r) {
      const msg = r.text || '备份写入并验证成功，包含 ' + r.jobs + ' 个岗位和 ' + r.files + ' 份文件。'
      set('')
      repeat('')
      if (kind === 'restore') a.toast(msg)
      else result(msg)
    }
  }
  return (
    <Modal
      title={label}
      footer={
        out ? (
          <Button onClick={() => a.open(null)}>完成</Button>
        ) : (
          <Footer>
            <Button
              kind="primary"
              disabled={!!a.busy || password.trim().length < 12 || (save && password !== again)}
              onClick={run}
            >
              {save ? '选择保存位置' : '选择备份文件'}
            </Button>
          </Footer>
        )
      }
    >
      {out ? (
        <Notice>{out}</Notice>
      ) : (
        <div className="stack">
          {kind === 'restore' && (
            <Notice variant="warn">
              将先验证备份并要求系统确认。当前库会使用这次输入的口令制作回退副本。恢复后需要重设工作台口令、邮箱和模型。
            </Notice>
          )}
          <Field
            label={save ? '为此备份设置独立口令' : '输入备份口令'}
            help="至少 12 个字符。口令不会保存，请妥善保管。"
          >
            <input
              type="password"
              autoComplete="new-password"
              value={password}
              onChange={(e) => set(e.target.value)}
            />
          </Field>
          {save && (
            <Field label="再次输入" help={again && password !== again ? '两次口令不一致' : ''}>
              <input
                type="password"
                autoComplete="new-password"
                value={again}
                onChange={(e) => repeat(e.target.value)}
              />
            </Field>
          )}
          <small>使用 .jdbak 文件。日常导出不会清除本机记录。</small>
        </div>
      )}
    </Modal>
  )
}
function Pin() {
  const a = useDesk(),
    on = a.desk.has_pin
  const [clear, clearPin] = useState(false),
    [pin, set] = useState(''),
    [old, cur] = useState(''),
    [again, re] = useState('')
  const valid = (clear || (pin.trim().length >= 8 && pin === again)) && (!on || !!old)
  async function submit() {
    if (await a.call('pin', { old, pin: clear ? '' : pin }, clear ? '已关闭启动口令' : '工作台口令已保存'))
      a.open(null)
  }
  return (
    <Modal
      title={on ? '修改工作台口令' : '设置工作台口令'}
      footer={
        <Footer>
          <Button kind="primary" disabled={!valid || !!a.busy} onClick={submit}>
            {clear ? '确认关闭口令' : '保存口令'}
          </Button>
        </Footer>
      }
    >
      <div className="stack">
        <Notice>启动及手动锁定后需要此口令。请在启用前做好独立加密备份，遗忘口令无法直接解锁。</Notice>
        {on && (
          <>
            <Field label="原口令">
              <input autoComplete="off" type="password" value={old} onChange={(e) => cur(e.target.value)} />
            </Field>
            <CheckBox checked={clear} onChange={(e) => clearPin(e.target.checked)}>
              关闭工作台口令
            </CheckBox>
          </>
        )}
        {!clear && (
          <>
            <Field label="新口令（至少 8 个字符）">
              <input
                autoComplete="new-password"
                type="password"
                value={pin}
                onChange={(e) => set(e.target.value)}
              />
            </Field>
            <Field label="再次输入" help={again && pin !== again ? '两次口令不一致' : ''}>
              <input
                type="password"
                autoComplete="new-password"
                value={again}
                onChange={(e) => re(e.target.value)}
              />
            </Field>
          </>
        )}
      </div>
    </Modal>
  )
}
function Batch() {
  const a = useDesk()
  const list = a.desk.jobs.filter((j) => isQueue(j) && a.reviewed.has(j.sig) && !j.blockers.length)
  async function save() {
    if (
      await a.call(
        'approve_many',
        { items: list.map((j) => [j.id, j.sig]) },
        '已批准 ' + list.length + ' 份材料，未提交',
      )
    )
      a.go({ tab: 'review', scope: 'approved' })
  }
  return (
    <Modal
      title="批量审核已核对的版本"
      sub="只保存批准记录。投递仍需逐一确认渠道。"
      footer={
        <Footer>
          <Button
            icon={Check}
            kind="primary"
            onClick={save}
            disabled={!!a.busy || !list.length || list.length > 60}
          >
            批准 {list.length} 份
          </Button>
        </Footer>
      }
    >
      <div className="stack">
        {list.map((j) => (
          <div key={j.id} className="stack-item">
            <CheckBox checked={a.reviewed.has(j.sig)} onChange={(e) => a.mark(j.sig, e.target.checked)}>
              {jobName(j)}
            </CheckBox>
            <p className="url">
              {channel(j)} · {j.channel === 'mail' ? j.recipient : j.source}
            </p>
            <small>
              {findDoc(a.desk, j.doc)?.name} · {j.sig.slice(0, 12)}
            </small>
          </div>
        ))}
        {!list.length && <p>没有已勾选的岗位。</p>}
        {list.length > 60 && <Notice variant="warn">一次最多审核 60 份。</Notice>}
      </div>
    </Modal>
  )
}
export function Dialogs({ dialog: t }: { dialog: Dialog }) {
  const a = useDesk()
  const j = findJob(a.desk, 'id' in t ? t.id : undefined)
  switch (t.kind) {
    case 'run':
      return <RunNow />
    case 'leads':
      return <LeadTransfer />
    case 'note':
      return <Note j={j} />
    case 'edit':
      return <Editor j={j} />
    case 'stage':
    case 'confirm':
    case 'unsent':
      return j ? <Stage j={j} kind={t.kind} /> : null
    case 'bind':
      return j ? <Bind j={j} /> : null
    case 'draft':
      return j ? (
        <Draft j={j} text={t.text} proposal={a.desk.proposals.find((p) => p.id === t.proposal)} />
      ) : null
    case 'document': {
      const f = findDoc(a.desk, t.id)
      return f ? (
        <Modal
          title="简历预览"
          wide
          sub={f.name}
          footer={
            <Footer close="关闭">
              <Button
                icon={ArrowDownToLine}
                disabled={!!a.busy}
                onClick={() => a.call('export', { id: t.id }, '已导出普通文件，请妥善保管')}
              >
                导出未加密副本
              </Button>
            </Footer>
          }
        >
          <Preview file={f} />
        </Modal>
      ) : null
    }
    case 'prompt':
      return <AskModel id={t.id} purpose={t.purpose} text={t.text} />
    case 'proposal': {
      const p = a.desk.proposals.find((p) => p.id === t.id)
      return p ? <Compare p={p} /> : null
    }
    case 'pin':
      return <Pin />
    case 'batch':
      return <Batch />
    case 'backup':
    case 'test_backup':
    case 'restore':
      return <Backup kind={t.kind} />
    case 'archive':
    case 'removeFeed': {
      const feed = t.kind === 'removeFeed'
      const label = feed ? '移除岗位来源' : j?.archived ? '恢复到岗位库' : '归档岗位'
      const doIt = async () => {
        if (await a.call(feed ? 'drop_feed' : 'archive', { id: t.id }, '已保存更改')) a.open(null)
      }
      return (
        <Modal
          title={label}
          sub={feed ? a.desk.feeds.find((f) => f.id === t.id)?.name : j ? jobName(j) : ''}
          footer={
            <Footer>
              <Button kind="primary" onClick={doIt} disabled={!!a.busy}>
                {label}
              </Button>
            </Footer>
          }
        >
          <p>
            {feed
              ? '移除后不再读取这个来源，已导入的岗位和材料会保留。'
              : j?.archived
                ? '恢复后可在岗位库中查看。原来的审核批准不会恢复。'
                : '归档后不再参加筛选，未用的批准会取消。投递历史、消息与附件保留，随时可从已归档中恢复。'}
          </p>
        </Modal>
      )
    }
  }
}
function Draft({ j, proposal, text }: { j: Job; proposal?: Proposal; text?: string }) {
  const a = useDesk()
  const [draft, set] = useState('')
  const [loaded, ready] = useState(false)
  const [warning, warn] = useState('')
  const [source, choose] = useState('')
  const f = findDoc(a.desk, j.doc)
  const [original, base] = useState('')
  const [tpl, template] = useState('')
  const [dirty, change] = useState(false)
  useEffect(() => {
    let cancel = false
    ;(async () => {
      const fromOwner = (await rpc<{ text: string }>('draft_text', { id: j.id })).text
      let content = f?.text || ''
      if (!content && f?.kind === 'docx') {
        try {
          content = (await rpc<{ text: string }>('preview', { id: f.id })).text
        } catch {
          /* Keep the profile draft available. */
        }
      }
      if (cancel) return
      template(fromOwner)
      base(content)
      let initial = text || content || fromOwner
      choose(content ? '已选文档正文' : '个人资料')
      if (proposal) {
        const exact = proposal.original
        if (exact && initial.includes(exact) && initial.indexOf(exact) === initial.lastIndexOf(exact)) {
          initial = initial.replace(exact, () => proposal.proposed)
          warn('已在新稿中替换唯一匹配的原段落。请核对事实、格式和篇幅后保存。')
        } else {
          warn('未找到唯一对应段落。下方保留原稿，请对照建议手工修改。')
        }
      }
      set(initial)
      ready(true)
    })().catch(() => {
      if (!cancel) {
        warn('无法准备正文，可手工粘贴后再保存。')
        ready(true)
      }
    })
    return () => {
      cancel = true
    }
  }, [j.id])
  const [closing, ask] = useState(false)
  const close = () => {
    if (!dirty || closing) a.open(null)
    else ask(true)
  }
  async function save() {
    const r = await a.call(
      'save_draft',
      { id: j.id, version: j.version, text: draft, proposal: proposal?.id || '' },
      isOpen(j) ? '已保存新稿，待本人审核' : '已保存新稿，历史附件保持不变',
    )
    if (r) a.go({ ...a.page, job: j.id, pane: 'resume' }, true)
  }
  return (
    <Modal
      title="编辑 Word 新稿"
      sub={jobName(j) + ' · 新文件采用工作台的版式，原件保留'}
      close={close}
      wide
      footer={
        closing ? (
          <>
            <span>有未保存修改</span>
            <Button onClick={() => ask(false)}>继续编辑</Button>
            <Button kind="primary" onClick={close}>
              放弃修改
            </Button>
          </>
        ) : (
          <Footer back={close}>
            <Button
              kind="primary"
              icon={Save}
              disabled={!!a.busy || !loaded || draft.trim().length < 16 || draft.length > 12000}
              onClick={save}
            >
              另存新版本
            </Button>
          </Footer>
        )
      }
    >
      {!loaded ? (
        <Spinner />
      ) : (
        <div className="stack">
          {!!warning && <Notice variant="warn">{warning}</Notice>}
          {proposal && (
            <details open>
              <summary>对照模型建议 · {proposal.source}</summary>
              <p className="prose">{proposal.proposed}</p>
            </details>
          )}
          <div className="row space wrap-row">
            <small>
              来源　{source || '手工输入'} · {draft.length} 字
            </small>
            {!proposal && !!original && (
              <Button
                small
                disabled={dirty}
                onClick={() => {
                  if (source === '个人资料') {
                    choose('已选文档正文')
                    set(original)
                  } else {
                    choose('个人资料')
                    set(tpl)
                  }
                }}
              >
                改用{source === '个人资料' ? '已选文档正文' : '个人资料'}
              </Button>
            )}
          </div>
          <textarea
            aria-label="简历正文"
            className="editor"
            rows={15}
            value={draft}
            onChange={(e) => {
              set(e.target.value)
              change(true)
            }}
          />
          <small>首行写姓名。小标题独占一行，加上【】即可应用标题格式。只保留可核实的个人事实。</small>
        </div>
      )}
    </Modal>
  )
}
function AskModel({ id = '', purpose, text }: { id?: string; purpose: Purpose; text?: string }) {
  const a = useDesk(),
    d = a.desk
  const j = findJob(d, id)
  const search = purpose === 'search'
  const research = purpose === 'research'
  const web = search || research
  const rewrite = purpose === 'rewrite'
  const heading = research
    ? '补查企业和招聘条件'
    : search
      ? '模型检索'
      : rewrite
        ? '按岗位改写项目'
        : '评估岗位条件'
  const [profile, choose] = useState(web ? d.search_profile : d.provider.id)
  const chosen = d.providers.find((item) => item.id === profile)
  const o = d.owner,
    r = d.rules
  const [selection, select] = useState(
    text ??
      (web
        ? ''
        : rewrite
          ? o.projects
          : [
              r.year + ' 届普通本科，专业为' + (r.major || '未填写') + '。',
              r.no_code ? '不具备编程能力。' : '',
              r.no_experience ? '无正式工作经验。' : '',
              r.english_support ? '英语口语需要准备。' : '',
              r.overseas ? '可以长期驻外。' : '',
              '固定月薪偏好 ' + r.floor + ' 元及以上。',
            ].join('')),
  )
  const [preview, show] = useState<Prompt | null>(null)
  const [allow, consent] = useState(false)
  const [loading, pending] = useState(false)
  const [round, finish] = useState<Round>()
  const [err, fail] = useState('')
  const [ticket, track] = useState('')
  const current = a.task?.id === ticket ? a.task : null
  const occupied = a.task?.state === 'running'
  useEffect(() => {
    if (!current || current.state === 'running') return
    track('')
    a.clearTask()
    if (current.result?.proposal) a.open({ kind: 'proposal', id: current.result.proposal.id })
    else if (current.result?.run) finish(current.result.run)
    else if (research && current.state === 'done') {
      a.open(null)
      a.toast(current.result?.text || '企业调查已完成，请核查来源。')
    } else fail(current.message || '未收到任务结果，请重新确认后再试。')
  }, [current])
  function resetSelection(s: string) {
    select(s)
    show(null)
    consent(false)
  }
  async function make() {
    pending(true)
    fail('')
    try {
      const p = await rpc<Prompt>('model_preview', { id, kind: purpose, text: selection, profile })
      show(p)
      consent(false)
    } catch (e) {
      fail(typeof e === 'string' ? e : '暂时无法准备模型请求。')
    } finally {
      pending(false)
    }
  }
  async function send() {
    if (!preview || !allow || !chosen) return
    fail('')
    const out = await a.call('ask', {
      id,
      profile,
      kind: purpose,
      text: selection,
      sig: preview.signature,
      consent: true,
    })
    if (out?.task) track(out.task.id)
    consent(false)
  }
  if (current?.state === 'running') return <WaitForTask task={current} />
  if (round)
    return (
      <Modal
        title="搜岗结果"
        sub="新线索尚未核实，请逐项核对企业官网。"
        footer={
          <Footer close="关闭">
            <Button kind="primary" onClick={() => a.go({ tab: 'jobs', scope: 'all', selected: round.id })}>
              查看本次线索
            </Button>
          </Footer>
        }
      >
        <RoundSummary run={round} />
      </Modal>
    )
  return (
    <Modal
      title={heading}
      sub={j ? jobName(j) : '按当前偏好查找公开岗位。每次确认后执行一轮。'}
      wide
      footer={
        <Footer
          back={
            preview
              ? () => {
                  show(null)
                  consent(false)
                  fail('')
                }
              : undefined
          }
          close={preview ? '返回修改' : '取消'}
        >
          {preview ? (
            <Button kind="primary" icon={Send} disabled={!!a.busy || occupied || !allow} onClick={send}>
              {a.busy ? '正在启动' : '确认发送本次请求'}
            </Button>
          ) : (
            <Button
              kind="primary"
              icon={ArrowRight}
              disabled={
                !chosen ||
                (web && !chosen.web_search) ||
                loading ||
                !!a.busy ||
                (rewrite && selection.trim().length < 4)
              }
              onClick={make}
            >
              {search ? '预览搜岗请求' : '预览实际请求'}
            </Button>
          )}
        </Footer>
      }
    >
      <div className="stack">
        {search && !preview && <RunModes value="search" />}
        <ModelChoice
          profile={profile}
          search={web}
          disabled={loading || !!a.busy}
          change={(id) => {
            choose(id)
            show(null)
            consent(false)
            fail('')
          }}
        />
        {err && <Notice variant="warn">{err}</Notice>}
        {err && search && (
          <div>
            <Button onClick={() => a.open({ kind: 'run' })}>改用本机筛选</Button>
          </div>
        )}
        {occupied && <Notice>另一项任务正在运行，请先关闭弹窗，在页面顶部查看或停止。</Notice>}
        {loading ? (
          <Spinner text="正在本机整理请求" />
        ) : preview ? (
          <>
            <Notice>
              接收方　{preview.endpoint} · {chosen?.model || '默认模型'}
              <br />
              {research
                ? '只发送预览中的企业、岗位和检索要求，返回的信息需要核对出处。'
                : search
                  ? '本次按偏好查找公开岗位，审核模式下会在本机整理初稿。'
                  : '仅发送下面的提示和所选文字，不发送简历文件。'}{' '}
              远端模型可能产生费用。
            </Notice>
            <div className="request">
              <h3>任务说明</h3>
              <p className="prose">{preview.system}</p>
              <h3>发送内容</h3>
              <p className="prose">{preview.user}</p>
            </div>
            <CheckBox checked={allow} disabled={!!a.busy} onChange={(e) => consent(e.target.checked)}>
              我已检查上述内容，同意发送给所选模型{web ? '并检索公开信息' : ''}
            </CheckBox>
            <small>可转到后台或随时停止。连续 60 秒无进展会停止，最长等待 {web ? 180 : 90} 秒。</small>
          </>
        ) : research ? (
          <Notice>
            查找招聘规模、经验和院校要求、薪资构成与员工反馈。公开信息按来源保存，未证实的说法不会作为硬性门槛。
          </Notice>
        ) : search ? (
          <div className="stack tight">
            <h3>本次搜岗范围</h3>
            <p className="prose">
              {r.directions || '按当前求职偏好'}　·　{r.cities || '不限城市'}
            </p>
            <small>
              {r.year} 届本科　·　{r.major || '专业待填写'}　·　
              {r.floor ? '固定月薪偏好 ' + r.floor + ' 元起' : '暂未设置月薪偏好'}
            </small>
            <Notice>只发送下一步预览的求职条件。新岗位会先去重、筛选并标记为待核实，不会自动投递。</Notice>
          </div>
        ) : (
          <>
            <p>
              {rewrite
                ? '默认填入个人资料中的项目段落。可以删减或换成其他准备修改的文字。'
                : '只填写希望模型用于判断的资料。'}
            </p>
            <Field
              label={rewrite ? '要改写的原段落' : '候选人条件'}
              help="会同时提供该岗位的公司、职位、工作地、薪资说明及要求。发送前可核对完整文字。"
            >
              <textarea
                rows={10}
                maxLength={9000}
                value={selection}
                onChange={(e) => resetSelection(e.target.value)}
              />
            </Field>
            {rewrite && (
              <div className="row wrap-row">
                <Button small onClick={() => resetSelection(o.projects)}>
                  个人项目
                </Button>
                <Button small onClick={() => resetSelection(o.activity)}>
                  校园经历
                </Button>
                <Button small onClick={() => resetSelection(o.skills)}>
                  技能
                </Button>
              </div>
            )}
            <small>请勿填写密钥或私人资料。系统会尝试遮盖常见凭据和联系方式，发送前请核对预览。</small>
          </>
        )}
      </div>
    </Modal>
  )
}
function Compare({ p }: { p: Proposal }) {
  const a = useDesk(),
    j = findJob(a.desk, p.job)
  if (!j) return null
  const stale = p.basis !== j.doc || (p.job_version != null && p.job_version !== j.version)
  const rewrite = p.comment === 'rewrite'
  const close = async () => {
    if (await a.call('dismiss', { id: p.id }, '建议已归入历史')) a.open(null)
  }
  return (
    <Modal
      title={rewrite ? '原文与建议对照' : '岗位评估建议'}
      wide
      sub={jobName(j) + ' · ' + p.source + ' · ' + stamp(p.at)}
      footer={
        <>
          <Button disabled={!!a.busy} kind="text" onClick={close}>
            标为已处理
          </Button>
          <Button onClick={() => a.open(null)}>稍后再看</Button>
          {rewrite && (
            <Button
              kind="primary"
              icon={FileText}
              disabled={stale}
              onClick={() => a.open({ kind: 'draft', id: p.job, proposal: p.id })}
            >
              在新稿中核对
            </Button>
          )}
        </>
      }
    >
      <div className="stack">
        <Notice variant="warn">
          {stale
            ? '岗位或材料已变更，请重新生成建议。'
            : '模型建议可能有误。请核对经历、数字和限制，原文件尚未改变。'}
        </Notice>
        <div className="settings-grid compare">
          <div>
            <h3>{rewrite ? '原文' : '提供的条件'}</h3>
            <p className="prose">{p.original || '此模型没有读取简历原文。可进入新稿，对照建议手动调整。'}</p>
          </div>
          <div>
            <h3>{rewrite ? '建议稿' : '模型判断'}</h3>
            <p className="prose">{p.proposed}</p>
          </div>
        </div>
      </div>
    </Modal>
  )
}
