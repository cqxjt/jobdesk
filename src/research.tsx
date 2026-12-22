import { useState } from 'react'
import { ArrowUpRight, ChevronRight, Plus, Search, Trash2 } from 'lucide-react'
import { dateOnly, goJob, localTime, stamp, webHost, type Job } from './data'
import { Badge, Button, Field, IconButton, Modal, Section, useDesk } from './shared'
import './research.css'

const questions = {
  hiring: ['招聘规模', '本岗位招多少人？和上年相比有增加吗？'],
  education: ['院校与专业', '普通本科是否符合初筛条件？有专业限制吗？'],
  experience: ['经验与届别', '是否接受应届生？实习是硬性要求吗？'],
  pay: ['薪资构成', '固定月薪是多少？有哪些提成和补贴？'],
  reputation: ['面试与口碑', '同城同岗位有近期面经或在职反馈吗？'],
  other: ['其他信息', '补充公开信息'],
}
const sources = { official: '企业官方', media: '媒体或高校', community: '个人分享', other: '其他来源' }
type Topic = keyof typeof questions
type Source = keyof typeof sources
type Evidence = {
  id: string
  job: string
  company: string
  kind: Source
  topic: Topic
  text: string
  url: string
  published: string
  at: string
  via: string
}
const topics = Object.keys(questions) as Topic[]

function SourceForm({ job, initial, close }: { job: Job; initial: Topic; close: (saved?: Topic) => void }) {
  const a = useDesk()
  const [kind, setKind] = useState<Source>('official')
  const [topic, setTopic] = useState<Topic>(initial)
  const [url, setUrl] = useState('')
  const [text, setText] = useState('')
  const [published, setPublished] = useState('')
  async function save() {
    const res = await a.call(
      'research_add',
      { job: job.id, topic, kind, text: text.trim(), url: url.trim(), published },
      '已保存调查来源',
    )
    if (res?.id) close(topic)
  }
  return (
    <Modal
      title="添加调查来源"
      sub={job.company + ' · ' + job.title}
      close={() => close()}
      footer={
        <>
          <Button onClick={() => close()} disabled={!!a.busy}>
            取消
          </Button>
          <Button kind="primary" onClick={save} disabled={!!a.busy || !url.trim() || text.trim().length < 3}>
            保存来源
          </Button>
        </>
      }
    >
      <div className="stack tight">
        <div className="two-fields">
          <Field label="调查主题">
            <select value={topic} onChange={(e) => setTopic(e.target.value as Topic)}>
              {topics.map((k) => (
                <option value={k} key={k}>
                  {questions[k][0]}
                </option>
              ))}
            </select>
          </Field>
          <Field label="来源类型">
            <select value={kind} onChange={(e) => setKind(e.target.value as Source)}>
              {Object.entries(sources).map(([k, label]) => (
                <option value={k} key={k}>
                  {label}
                </option>
              ))}
            </select>
          </Field>
        </div>
        <Field label="公开原文网址" help="仅限 HTTPS 公开页面，请去掉个人账号、票据和登录链接。">
          <input
            type="url"
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            maxLength={2500}
            placeholder="https://"
          />
        </Field>
        <Field label="发布日期（选填）">
          <input
            type="date"
            value={published}
            max={dateOnly(localTime())}
            onChange={(e) => setPublished(e.target.value)}
          />
        </Field>
        <Field label="内容摘要" help="注明对应的地区和招聘批次。个人经历仅供参考，请勿记录联系方式。">
          <textarea
            rows={4}
            maxLength={600}
            value={text}
            placeholder={questions[topic][1]}
            onChange={(e) => setText(e.target.value)}
          />
        </Field>
      </div>
    </Modal>
  )
}

function SourceRow({ row, job }: { row: Evidence; job: Job }) {
  const a = useDesk()
  const [confirm, ask] = useState(false)
  const excerpt = row.id.startsWith('posting:')
  const host = webHost(row.url)
  const age = (Date.now() - Date.parse(dateOnly(row.published))) / 86400000
  const type = excerpt
    ? job.source_kind && job.source_kind !== '待核实'
      ? job.source_kind
      : '岗位原文'
    : sources[row.kind]
  const unverified = excerpt ? !job.source_ok : row.via !== '手动记录'
  return (
    <div className="invest-source">
      <div className="row wrap-row">
        <Badge
          color={row.kind === 'community' ? 'purple' : row.kind === 'official' ? 'blue' : 'grey'}
          dot={false}
        >
          {type}
        </Badge>
        <small>
          {row.via}
          {unverified ? ' · 待核实' : ''}
        </small>
        <span className="grow" />
        {!excerpt && (
          <IconButton title="移除调查记录" icon={Trash2} disabled={!!a.busy} onClick={() => ask(true)} />
        )}
      </div>
      <p>{row.text}</p>
      <div className="row wrap-row">
        <small>
          {row.published ? (excerpt ? '来源日期 ' : '发布于 ') + dateOnly(row.published) : '发布日期不详'}
        </small>
        {age > 180 && <small className="warning">已超过 180 天</small>}
        <small>{stamp(row.at)} 收录</small>
        {host && (
          <button
            type="button"
            className="invest-link"
            title={row.url}
            onClick={() => a.call(excerpt ? 'source' : 'research_open', { id: excerpt ? job.id : row.id })}
          >
            {host}
            <ArrowUpRight size={13} />
          </button>
        )}
      </div>
      {confirm && (
        <div className="row wrap-row">
          <small>仅移除这一条调查记录？</small>
          <Button small onClick={() => ask(false)}>
            保留
          </Button>
          <Button
            small
            kind="text"
            disabled={!!a.busy}
            onClick={() => a.call('research_remove', { id: row.id }, '已移除调查记录')}
          >
            确认移除
          </Button>
        </div>
      )}
    </div>
  )
}

export function ResearchPanel({ job }: { job: Job }) {
  return <ResearchDetail key={job.id} job={job} />
}
function ResearchDetail({ job }: { job: Job }) {
  const a = useDesk()
  const all = (a.desk as typeof a.desk & { research?: Evidence[] }).research || []
  const rows = all.filter((r) => r.job === job.id && r.company === job.company)
  const related = a.desk.jobs.filter((j) => j.company === job.company && j.id !== job.id && !j.archived)
  const [active, show] = useState<Topic | null>(null)
  const [adding, setAdding] = useState(false)
  const domains = new Set(rows.map((r) => webHost(r.url)).filter(Boolean))
  const groups = topics.map((topic) => ({ topic, entries: rows.filter((r) => r.topic === topic) }))
  const missing = groups.filter((g) => !g.entries.length && g.topic !== 'other').length
  return (
    <article className="card invest">
      <Section title="企业调查">
        <div className="row wrap-row">
          <Button small icon={Plus} onClick={() => setAdding(true)}>
            添加来源
          </Button>
          <Button
            small
            icon={Search}
            kind="soft"
            disabled={job.archived || a.task?.state === 'running'}
            onClick={() => a.open({ kind: 'prompt', id: job.id, purpose: 'research' })}
          >
            联网补查
          </Button>
        </div>
      </Section>
      <p className="muted">
        {domains.size ? '资料来自 ' + domains.size + ' 个网站' : '尚未记录来源网址'}
        {missing > 0 ? '，还有 ' + missing + ' 项缺少线索' : ''}。
        {domains.size < 2 ? '建议补查不同来源。' : '可展开对照原文。'}面经仅供参考。
      </p>
      {groups.map(({ topic, entries }) => {
        if (topic === 'other' && !entries.length) return null
        const [label, question] = questions[topic]
        const open = active === topic
        const unverified =
          entries[0] && !entries[0].id.startsWith('posting:') && entries[0].via !== '手动记录'
        return (
          <div key={topic} className="invest-topic">
            <button type="button" aria-expanded={open} onClick={() => show(open ? null : topic)}>
              <b>{label}</b>
              <span className={'ellipsis' + (!entries.length ? ' muted' : '')}>
                {entries[0]?.text || question}
              </span>
              <small className={unverified ? 'warning' : ''}>
                {unverified ? '待核 · ' : ''}
                {entries.length ? entries.length + ' 条' : '待查'}
              </small>
              <ChevronRight size={15} />
            </button>
            {open && (
              <div className="invest-list">
                <small>{question}</small>
                {entries.map((r) => (
                  <SourceRow key={r.id} row={r} job={job} />
                ))}
                <Button small kind="text" icon={Plus} onClick={() => setAdding(true)}>
                  补充{label}
                </Button>
              </div>
            )}
          </div>
        )
      })}
      {!!related.length && (
        <details className="invest-related">
          <summary>同公司其他岗位（{related.length}）</summary>
          {related.map((j) => (
            <Button key={j.id} small kind="text" onClick={() => goJob(a, j)}>
              {j.title} · {j.city || '地点待核实'}
            </Button>
          ))}
        </details>
      )}
      {adding && (
        <SourceForm
          job={job}
          initial={active || 'hiring'}
          close={(saved) => {
            setAdding(false)
            if (saved) show(saved)
          }}
        />
      )}
    </article>
  )
}
