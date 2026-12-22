import { useState } from 'react'
import { ResearchPanel } from './research'
import { RiskPanel } from './risk'
import { Feedback } from './learning'
import { TailoringPanel } from './tailoring'
import {
  Archive,
  ArchiveRestore,
  ArrowDownToLine,
  ArrowUpRight,
  Check,
  ChevronRight,
  Clock,
  ExternalLink,
  FileCheck,
  FilePenLine,
  FilePlus2,
  FileText,
  Layers3,
  MessageCirclePlus,
  Pencil,
  ReceiptText,
  RotateCcw,
  Send,
  ShieldCheck,
  Sparkles,
  Upload,
} from 'lucide-react'
import {
  channel,
  displaySource,
  docsFor,
  eventsFor,
  filed,
  findDoc,
  findJob,
  isOpen,
  isPast,
  jobName,
  modelName,
  money,
  stamp,
  status,
  tone,
  webHost,
  type Job,
  type Pane,
} from './data'
import {
  Badge,
  Button,
  CheckBox,
  Company,
  Crumb,
  Empty,
  FileLine,
  IconButton,
  More,
  Notice,
  Pills,
  Section,
  useDesk,
} from './shared'
import { Preview } from './preview'

function Source({ j, small = false }: { j: Job; small?: boolean }) {
  const a = useDesk()
  return (
    <Button
      small={small}
      kind={small ? 'quiet' : 'primary'}
      disabled={!j.source}
      title={j.source}
      onClick={() => a.call('source', { id: j.id })}
    >
      {displaySource(j)}
      <ExternalLink size={15} />
    </Button>
  )
}
function Evidence({ j }: { j: Job }) {
  const a = useDesk()
  const file = findDoc(a.desk, j.sent_doc || j.pending_doc || j.doc)
  const msgs = eventsFor(a.desk, j).filter((m) => !m.done)
  const hint = msgs.find((m) => m.kind === 'reminder' || m.due) || msgs[0]
  const go = (pane: Pane) => a.go({ ...a.page, pane }, true)
  return (
    <div className="stack tight">
      <section className="card">
        <Section title="投递进度">
          <Badge>{status(j)}</Badge>
        </Section>
        <div className="pulse-line">
          <i className={tone(hint?.title || status(j))} />
          <div>
            <strong>
              {hint?.title ||
                (j.approved
                  ? '材料已审核，尚未投递'
                  : j.pending
                    ? '等待核实提交结果'
                    : j.confirmed
                      ? j.stage
                      : j.check.hard.length
                        ? '有硬性条件不符合'
                        : !j.source_ok
                          ? '先核对岗位是否在招'
                          : j.qualification_ok
                            ? '核对实际投递版本'
                            : '核对学历和实际要求')}
            </strong>
            <small>
              {hint
                ? (j.date_only && hint.kind === 'receipt' ? filed(j) : stamp(hint.at, true)) +
                  ' · ' +
                  hint.via
                : j.pending
                  ? '收到凭据前暂停再次提交'
                  : channel(j) +
                    ' · ' +
                    (j.approved ? '等待最终确认' : j.confirmed ? '已核实投递' : '尚无投递回执')}
            </small>
          </div>
        </div>
        <More click={() => go('progress')}>查看投递进度</More>
        {j.progress_url && (
          <Button small kind="text" onClick={() => a.call('timeline', { id: j.id })}>
            官网进度
            <ExternalLink size={13} />
          </Button>
        )}
      </section>
      <section className="card">
        <Section title={j.confirmed ? '已投简历' : j.pending ? '发起时的简历' : '对应简历'}>
          <FileText size={17} />
        </Section>
        <FileLine file={file} sub={j.confirmed ? filed(j) + ' · 只读' : undefined} />
        <div className="cta-pair">
          <Button small onClick={() => go('resume')}>
            {file ? '预览简历' : '准备简历'}
          </Button>
          <Button
            small
            icon={Sparkles}
            kind="soft"
            onClick={() => a.open({ kind: 'prompt', purpose: 'rewrite', id: j.id })}
          >
            请 {modelName(a.desk)} 改稿
          </Button>
        </div>
      </section>
      {isOpen(j) && !j.check.hard.length && (
        <section className="card">
          <Section title="投递前核对">
            <ShieldCheck size={17} />
          </Section>
          <div className="check-list">
            {[
              [j.source_ok, '官方来源和在招状态'],
              [j.qualification_ok, '本人资格及岗位条件'],
              [!!j.doc, '对应简历版本'],
            ].map(([yes, text]) => (
              <div key={String(text)} className={yes ? 'checked' : ''}>
                <i>{yes && <Check size={11} />}</i>
                {text}
              </div>
            ))}
          </div>
          <Button
            kind={j.approved ? 'primary' : 'soft'}
            className="full"
            onClick={() => go('review')}
          >
            {j.approved ? '查看批准版本并继续' : '核对并审核材料'}
            <ChevronRight size={15} />
          </Button>
        </section>
      )}
    </div>
  )
}
function Summary({ j }: { j: Job }) {
  const a = useDesk()
  const questions = j.check.watch.filter((w) => !(j.confirmed && w.includes('来源')))
  const proposals = a.desk.proposals.filter((p) => !p.resolved && p.job === j.id)
  return (
    <div className="detail-grid">
      <div className="stack tight">
        <article className="card description">
          <Section title="岗位简介">
            {isOpen(j) && (
              <Button
                small
                kind="text"
                icon={Pencil}
                onClick={() => a.open({ kind: 'edit', id: j.id })}
              >
                编辑
              </Button>
            )}
          </Section>
          <div className="summary-pay">
            <b>{j.salary ? money(j.salary) + ' / 月' : '固定月薪待核实'}</b>
            {j.batch && (
              <Badge dot={false} color="grey">
                {j.batch}
              </Badge>
            )}
            {j.direction && (
              <Badge dot={false} color="grey">
                {j.direction}
              </Badge>
            )}
          </div>
          {j.pay && <p className="muted">{j.pay}</p>}
          <hr />
          <h3>职责与要求</h3>
          <p className="prose">{j.jd || '还没有岗位原文，建议先补充职责、毕业届别及硬性条件。'}</p>
          {j.notes && (
            <>
              <h3>岗位核对记录</h3>
              <p className="prose">{j.notes}</p>
            </>
          )}
          {!!j.check.fit.length && (
            <>
              <h3>与个人条件的匹配点</h3>
              <div className="chips">
                {j.check.fit.map((v) => (
                  <span key={v}>{v}</span>
                ))}
              </div>
            </>
          )}
          {!!j.check.hard.length && (
            <>
              <h3 className="warning">筛选拦截</h3>
              <p>{j.check.hard.join('、')}</p>
            </>
          )}
          {!!questions.length && (
            <>
              <h3 className="warning">还需核实</h3>
              <p>{questions.join('、')}</p>
            </>
          )}
          {j.deadline && (
            <p>
              <b>报名截止　</b>
              {stamp(j.deadline)} {isPast(j.deadline) && ' · 已截止'}
            </p>
          )}
          <div className="doc-scope">
            <span>
              {j.source_date || j.added.slice(0, 10)} · {j.origin} · {j.source_kind || '来源待核'}
            </span>
            {j.source && (
              <button title={j.source} onClick={() => a.call('source', { id: j.id })}>
                {webHost(j.source)} <ArrowUpRight size={13} />
              </button>
            )}
          </div>
          <div className="row space wrap-row">
            <Button
              icon={Sparkles}
              small
              kind="soft"
              onClick={() => a.open({ kind: 'prompt', purpose: 'assess', id: j.id })}
            >
              请 {modelName(a.desk)} 评估条件
            </Button>
            <Button
              small
              kind="text"
              icon={j.archived ? ArchiveRestore : Archive}
              disabled={!!j.pending}
              onClick={() => a.open({ kind: 'archive', id: j.id })}
            >
              {j.archived ? '恢复岗位' : '归档岗位'}
            </Button>
          </div>
        </article>
        <Feedback key={j.id} job={j} />
        <RiskPanel job={j} />
        <ResearchPanel job={j} />
        {proposals.length > 0 && (
          <div className="card">
            <Section title="模型建议" num={proposals.length} />
            {proposals.map((p) => (
              <div className="stack-item" key={p.id}>
                <More click={() => a.open({ kind: 'proposal', id: p.id })}>
                  {p.source} · {p.comment === 'assess' ? '岗位评估' : '修改建议'} · {stamp(p.at)}
                </More>
              </div>
            ))}
          </div>
        )}
      </div>
      <Evidence j={j} />
    </div>
  )
}
function Progress({ j }: { j: Job }) {
  const a = useDesk(),
    d = a.desk
  const logs = d.audit.filter((e) => e.job === j.id).reverse()
  const history = eventsFor(d, j)
  const packet = d.packets.find((p) => p.id === (j.sent_packet || j.pending))
  return (
    <div className="detail-grid">
      <section className="stack tight">
        <div className="card">
          <Section title="投递时间线">
            <Button
              small
              kind="quiet"
              icon={MessageCirclePlus}
              onClick={() => a.open({ kind: 'note', id: j.id })}
            >
              补充记录
            </Button>
          </Section>
          <div className="history">
            {history.map((m) => (
              <div key={m.id} className="history-item">
                <div className="row space">
                  <strong>{m.title}</strong>
                  <small>{j.date_only && m.kind === 'receipt' ? filed(j) : stamp(m.at)}</small>
                </div>
                <p className="prose">{m.body || '仅记录邮件标题'}</p>
                <small>
                  {m.via} {m.due ? ' · 提醒 ' + stamp(m.due) : ''} {m.done ? ' · 已办结' : ''}
                </small>
                {m.kind !== 'receipt' && (
                  <More page={{ tab: 'inbox', selected: m.id }}>消息详情</More>
                )}
              </div>
            ))}
            {!history.length && (
              <Empty
                title="还没有渠道记录"
                desc="可登记已提交的凭证、面试邀请或跟进事项。"
                icon={Clock}
              />
            )}
          </div>
        </div>
        <details className="card">
          <summary>本机操作记录 · {logs.length}</summary>
          <div className="audit">
            {logs.map((e, i) => (
              <div className="stack-item" key={i}>
                <strong>{e.what}</strong>
                <small>{e.at}</small>
                <p>{e.detail}</p>
              </div>
            ))}
          </div>
        </details>
      </section>
      <div className="stack tight">
        <aside className="card stack">
          <Section title="当前进度">
            <Badge>{status(j)}</Badge>
          </Section>
          {j.confirmed && (
            <p className="muted">
              {channel(j)} · {filed(j)}
            </p>
          )}
          {j.pending && (
            <Notice variant="warn">已发起，尚未确认成功。核验前不会允许再次发送。</Notice>
          )}
          {j.progress_url && (
            <Button icon={ExternalLink} onClick={() => a.call('timeline', { id: j.id })}>
              查看官网进度
            </Button>
          )}
          {j.confirmed && (
            <Button
              kind="primary"
              icon={Pencil}
              onClick={() => a.open({ kind: 'stage', id: j.id })}
            >
              更新进度
            </Button>
          )}
          <Button icon={ReceiptText} onClick={() => a.open({ kind: 'confirm', id: j.id })}>
            {j.confirmed ? '补充回执' : j.pending ? '登记成功回执' : '补录已投记录'}
          </Button>
          {j.pending && (
            <Button
              icon={RotateCcw}
              kind="text"
              onClick={() => a.open({ kind: 'unsent', id: j.id })}
            >
              已核实没有投出
            </Button>
          )}
          {!j.confirmed && !j.pending && (
            <p className="muted">
              补录仅用于已在其他渠道完成的投递。收到面试邀请后，可在消息中心登记。
            </p>
          )}
        </aside>
        {packet && (
          <aside className="card">
            <Section title="投递留档" />
            <p className="wrap">
              {packet.channel === 'mail' ? packet.target : webHost(packet.target)}
            </p>
            {packet.subject && <p>{packet.subject}</p>}
            {packet.body && (
              <details>
                <summary>查看邮件正文</summary>
                <p className="prose">{packet.body}</p>
              </details>
            )}
            {j.origin === '历史岗位整理' && (
              <small>根据历史记录导入，原始网申表或邮件全文未导入。</small>
            )}
            <div className="stack-item">
              <More click={() => a.go({ ...a.page, pane: 'resume' }, true)}>查看当时的简历</More>
            </div>
          </aside>
        )}
      </div>
    </div>
  )
}
function Resume({ j }: { j: Job }) {
  const a = useDesk()
  const d = a.desk
  const files = docsFor(d, j)
  const file = findDoc(d, j.sent_doc || j.pending_doc || j.doc)
  const extra = files.filter((f) => f.id !== file?.id)
  const proposals = d.proposals.filter(
    (p) => !p.resolved && p.job === j.id && p.comment === 'rewrite',
  )
  const canEdit = isOpen(j)
  return (
    <div className="review-grid">
      <section className="card preview-card">
        <Section title={j.confirmed ? '投递时的简历' : j.pending ? '本次发起的版本' : '当前简历'}>
          {file && (
            <IconButton
              icon={ArrowDownToLine}
              title="导出未加密副本"
              onClick={() => a.call('export', { id: file.id }, '已导出副本')}
            />
          )}
        </Section>
        {file ? (
          <>
            <FileLine file={file} />
            <Preview key={file.id} file={file} />
          </>
        ) : (
          <Empty title="还没有绑定简历" desc="先从简历库选择，也可以按岗位生成一份 Word 初稿。" />
        )}
      </section>
      <aside className="stack tight">
        <div className="card stack">
          <Section title="准备材料" />
          <TailoringPanel job={j} />
          {!canEdit && <Notice>历史附件保持原样。编辑只会另存一份新草稿。</Notice>}
          {canEdit && (
            <Button icon={Layers3} onClick={() => a.open({ kind: 'bind', id: j.id })}>
              从简历库选择
            </Button>
          )}
          {canEdit && (
            <Button
              icon={Upload}
              onClick={() => a.call('import', { id: j.id }, '已选择本机文件，原版本保留')}
            >
              导入并绑定
            </Button>
          )}
          <Button icon={FilePenLine} onClick={() => a.open({ kind: 'draft', id: j.id })}>
            {file?.kind === 'docx' ? '编辑为新版本' : '按个人资料起草 Word'}
          </Button>
          <Button
            icon={Sparkles}
            kind="soft"
            onClick={() => a.open({ kind: 'prompt', purpose: 'rewrite', id: j.id })}
          >
            请 {modelName(d)} 改稿
          </Button>
          {canEdit && !!file && !j.check.hard.length && (
            <Button
              kind="primary"
              icon={FileCheck}
              onClick={() => a.go({ ...a.page, pane: 'review' }, true)}
            >
              审核当前材料
            </Button>
          )}
          <small>本地起草会依据求职方向整理已有项目。模型改写需要你先查看并确认发送内容。</small>
        </div>
        {!!proposals.length && (
          <div className="card">
            <Section title="修改建议" num={proposals.length} />
            {proposals.map((p) => (
              <div className="stack-item" key={p.id}>
                <More click={() => a.open({ kind: 'proposal', id: p.id })}>
                  {p.source} · {stamp(p.at, true)}
                </More>
              </div>
            ))}
          </div>
        )}
        <section className="card">
          <Section title="其他版本" num={extra.length} />
          {!extra.length ? (
            <small>如果有新稿，会保留之前的版本。</small>
          ) : (
            extra.map((f) => (
              <div key={f.id} className="stack-item">
                <button
                  className="open-file"
                  onClick={() => a.open({ kind: 'document', id: f.id })}
                >
                  <FileLine file={f} />
                </button>
                <div className="row">
                  <Button small kind="text" onClick={() => a.open({ kind: 'document', id: f.id })}>
                    预览
                  </Button>
                  {canEdit && (
                    <Button
                      small
                      kind="text"
                      onClick={() =>
                        a.call('bind', { id: j.id, doc: f.id }, '已切换版本，需要重新审核')
                      }
                    >
                      使用这份
                    </Button>
                  )}
                </div>
              </div>
            ))
          )}
        </section>
      </aside>
    </div>
  )
}
function Verification({ j }: { j: Job }) {
  const a = useDesk()
  const [source, setSource] = useState(j.source_ok)
  const [match, setMatch] = useState(j.qualification_ok)
  const changed = source !== j.source_ok || match !== j.qualification_ok
  return (
    <div className="card stack">
      <Section title="核对岗位条件">
        <Source small j={j} />
      </Section>
      <p className="prose">{j.jd || '请先补全岗位信息'}</p>
      <p className="muted">
        {j.pay || '固定月薪未公开'}
        {j.salary ? ' · 固定底薪 ' + money(j.salary) : ''}
      </p>
      {j.notes && (
        <details>
          <summary>查看岗位核对记录</summary>
          <p className="prose">{j.notes}</p>
        </details>
      )}
      {!!j.check.watch.length && <Notice variant="warn">{j.check.watch.join('、')}</Notice>}
      <p className="url">{j.source || '还没有官网地址'}</p>
      <CheckBox disabled={!j.source} checked={source} onChange={(e) => setSource(e.target.checked)}>
        已核对企业官网、当前在招及投递入口
        {j.channel === 'mail' ? '和收件邮箱' : ''}
      </CheckBox>
      <CheckBox checked={match} onChange={(e) => setMatch(e.target.checked)}>
        已核实本人学历、专业、届别、经验和其他必备条件
      </CheckBox>
      <div className="row wrap-row">
        <Button
          small
          kind={changed ? 'primary' : 'quiet'}
          disabled={!changed || !j.source}
          onClick={() =>
            a.call(
              'check',
              { id: j.id, source_ok: source, qualification_ok: match },
              '已保存核实结果，请核对材料',
            )
          }
        >
          保存核实结果
        </Button>
        <Button small kind="text" icon={Pencil} onClick={() => a.open({ kind: 'edit', id: j.id })}>
          修订岗位
        </Button>
      </div>
    </div>
  )
}
function Review({ j }: { j: Job }) {
  const a = useDesk(),
    d = a.desk
  const [viewed, set] = useState(false)
  const [agreed, agree] = useState(false)
  const f = findDoc(d, j.doc)
  const mail = j.channel === 'mail'
  const canMark = viewed && !!f && !!j.sig && !j.blockers.length && agreed && !j.approved
  const marked = a.reviewed.has(j.sig)
  const goto = (pane: Pane) => a.go({ ...a.page, pane }, true)
  async function dispatch() {
    const out = await a.call('dispatch', {
      id: j.id,
      channel: j.channel,
      sig: j.sig,
    })
    if (out) {
      goto('progress')
      if (out.text) a.toast(out.text)
    }
  }
  if (!isOpen(j)) return <Progress j={j} />
  return (
    <>
      <div className="review-grid">
        <div className="card preview-card">
          <Section title="本次投递附件">
            <More click={() => goto('resume')}>管理版本</More>
          </Section>
          {!f ? (
            <Empty title="请选定一份简历">
              <Button icon={FilePlus2} onClick={() => goto('resume')}>
                准备材料
              </Button>
            </Empty>
          ) : (
            <>
              <FileLine
                file={f}
                extra={
                  <IconButton
                    title="导出未加密副本"
                    icon={ArrowDownToLine}
                    onClick={() => a.call('export', { id: f.id }, '已导出副本')}
                  />
                }
              />
              <Preview key={f.id} file={f} onComplete={() => set(true)} />
              <small className="digest">
                文件摘要　{f.digest.slice(0, 16)} · 变更附件、条件或收件人将撤销审批
              </small>
            </>
          )}
        </div>
        <div className="stack tight">
          {(!j.source_ok || !j.qualification_ok) && <Verification j={j} key={j.version} />}
          <div className="card stack">
            <Section title={mail ? '邮件内容' : '官网投递'}>
              <Badge>{status(j)}</Badge>
            </Section>
            <strong>
              {jobName(j)} · {j.city || '城市待核实'}
            </strong>
            {mail ? (
              <>
                <div className="key-values">
                  <span>发件人</span>
                  <b>{d.mailbox || '未连接邮箱'}</b>
                  <span>收件人</span>
                  <b>{j.recipient || '待补齐'}</b>
                  <span>主题</span>
                  <b>{j.subject || '待补齐'}</b>
                </div>
                <p className="prose mail-body">{j.body || '未填写正文'}</p>
                {!d.has_mail && <More page={{ tab: 'manager', section: 'mail' }}>配置邮箱</More>}
              </>
            ) : (
              <>
                <p className="url">{j.source || '待补充官网地址'}</p>
                <small>
                  通过审核后可打开官网，在浏览器完成登录和提交。本机保留本次版本，官网回执需另行核实。
                </small>
              </>
            )}
            {!!j.blockers.length ? (
              <Notice variant="warn">
                <b>还有 {j.blockers.length} 项需要处理</b>
                <ul>
                  {j.blockers.map((m, i) => (
                    <li key={i}>{m}</li>
                  ))}
                </ul>
              </Notice>
            ) : j.approved ? (
              <>
                <Notice>
                  已批准当前版本 · {stamp(j.approved_at)}
                  <br />
                  还未提交。下一步会弹出系统确认框。
                </Notice>
                <Button
                  kind="primary"
                  icon={mail ? Send : ExternalLink}
                  disabled={mail && !d.has_mail}
                  onClick={dispatch}
                >
                  {mail ? '最终确认并发送' : '打开官网开始网申'}
                </Button>
                <Button kind="text" onClick={() => a.call('unapprove', { id: j.id }, '已撤回审核')}>
                  撤回审核
                </Button>
              </>
            ) : (
              <>
                {!viewed && <small>请先查看完整附件，多页 PDF 需逐页预览。</small>}
                <CheckBox
                  disabled={!viewed}
                  checked={agreed}
                  onChange={(e) => {
                    agree(e.target.checked)
                    if (!e.target.checked) a.mark(j.sig, false)
                  }}
                >
                  已核对本次岗位、{mail ? '收件人、正文' : '官网地址'}
                  和附件，确认材料内容真实
                </CheckBox>
                <Button
                  icon={FileCheck}
                  kind="primary"
                  disabled={!canMark}
                  onClick={() =>
                    a.call('approve', { id: j.id, sig: j.sig }, '当前版本已通过审核，未发送')
                  }
                >
                  审核通过，暂不提交
                </Button>
                <CheckBox
                  disabled={!canMark}
                  checked={marked}
                  onChange={(e) => a.mark(j.sig, e.target.checked)}
                >
                  勾选当前版本，回待我审核页批量批准
                </CheckBox>
              </>
            )}
            <div className="row wrap-row">
              <Button
                icon={Pencil}
                small
                kind="text"
                onClick={() => a.open({ kind: 'edit', id: j.id })}
              >
                编辑投递内容
              </Button>
              <Button small kind="text" onClick={() => goto('summary')}>
                回岗位简介
              </Button>
            </div>
          </div>
        </div>
      </div>
    </>
  )
}
export function Details() {
  const a = useDesk(),
    p = a.page
  const j = findJob(a.desk, p.job)
  if (!j)
    return (
      <Empty title="该岗位已更新">
        <Button onClick={a.back}>返回列表</Button>
      </Empty>
    )
  const pane = p.pane || 'summary'
  const labels: Record<Pane, string> = {
    summary: '岗位简介',
    progress: '投递进度',
    resume: '对应简历',
    review: '审核材料',
  }
  const tabs: [string, string][] = [
    ['summary', '岗位简介'],
    ['progress', '投递进度'],
    ['resume', '对应简历'],
  ]
  if (isOpen(j)) tabs.push(['review', '审核材料'])
  return (
    <div className="role">
      <Crumb label={labels[pane]} />
      <div className="position-head">
        <Company name={j.company} large />
        <div className="grow">
          <h1>{j.title}</h1>
          <div className="subtitle">
            <span>{j.company}</span>
            {j.city && <span>{j.city}</span>}
            <span>{channel(j)}</span>
            {j.archived && <Badge color="grey">已归档</Badge>}
          </div>
        </div>
        <Source j={j} />
      </div>
      <div className="role-tabs">
        <Pills items={tabs} value={pane} change={(v) => a.go({ ...p, pane: v as Pane }, true)} />
      </div>
      {pane === 'summary' ? (
        <Summary j={j} />
      ) : pane === 'progress' ? (
        <Progress j={j} />
      ) : pane === 'resume' ? (
        <Resume j={j} />
      ) : (
        <Review key={j.version} j={j} />
      )}
    </div>
  )
}
