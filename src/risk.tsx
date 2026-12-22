import { useState } from 'react'
import { ArrowUpRight, ShieldCheck } from 'lucide-react'
import { isOpen, stamp, type Job } from './data'
import { Badge, Button, Field, Modal, Section, useDesk } from './shared'
import './risk.css'

type Assessment = {
  grade: string
  reason: string
  basis: string
  review: null | { at: string; checked: string[] }
  stale: boolean
  platform: boolean
  abroad: boolean
  direct: boolean
  checks: string[]
  events: number
  sites: number
  recent: number
  reports: string[]
  notices: { id: string; text: string; published: string; host: string; why: string }[]
}
const grades: Record<string, string> = {
  A: '多方核实',
  B: '基本核实',
  C: '存在疑点',
  D: '暂停处理',
  E: '拦截招聘',
}

function Review({ job, data, close }: { job: Job; data: Assessment; close: () => void }) {
  const desk = useDesk()
  const [grade, setGrade] = useState('')
  const [checked, setChecked] = useState<string[]>([])
  const [note, setNote] = useState('')
  const ready = job.source_ok && checked.length === data.checks.length
  const enough = data.sites >= 2 && data.events >= 2 && data.recent > 0
  const canSave =
    grade && note.trim().length >= 4 && (grade !== 'A' || enough) && (!['A', 'B'].includes(grade) || ready)
  async function save(reset = false) {
    const saved = await desk.call(
      reset ? 'risk_reset' : 'risk_review',
      { id: job.id, basis: data.basis, grade, note: note.trim(), checked },
      reset ? '已撤回本次风险复核' : '已保存本岗位的复核结果',
    )
    if (saved) close()
  }
  return (
    <Modal
      title="复核招聘风险"
      sub={job.company + ' · ' + job.title}
      close={close}
      footer={
        <>
          {data.review && !['D', 'E'].includes(data.grade) && (
            <Button onClick={() => save(true)} disabled={!!desk.busy}>
              撤回复核
            </Button>
          )}
          <Button onClick={close} disabled={!!desk.busy}>
            取消
          </Button>
          <Button kind="primary" onClick={() => save()} disabled={!!desk.busy || !canSave}>
            保存结论
          </Button>
        </>
      }
    >
      <div className="stack tight risk-review">
        <p className="muted">仅影响这条招聘。复核会撤销原投递批准，仍需单独确认资格、简历和投递。</p>
        <fieldset>
          <legend>已核实的内容</legend>
          {data.checks.map((c) => (
            <label key={c}>
              <input
                type="checkbox"
                checked={checked.includes(c)}
                onChange={(e) =>
                  setChecked(e.target.checked ? [...checked, c] : checked.filter((x) => x !== c))
                }
              />
              {c}
            </label>
          ))}
        </fieldset>
        <Field
          label="本次判断"
          help={
            data.direct
              ? '原文有明确风险要求，核对并更正前仅能标记为 E。'
              : 'A、B 需先核实岗位来源并勾选全部核查项。A 还需两个网站、两份不同摘要，其中至少一份发表于近 180 天。'
          }
        >
          <select value={grade} onChange={(e) => setGrade(e.target.value)}>
            <option value="">选择复核结果</option>
            {Object.entries(grades).map(([g, title]) => (
              <option
                key={g}
                value={g}
                disabled={
                  (data.direct && g !== 'E') || (g === 'A' && !enough) || (['A', 'B'].includes(g) && !ready)
                }
              >
                {g} · {title}
              </option>
            ))}
          </select>
        </Field>
        <Field label="复核依据" help="至少 4 个字。可在企业调查中添加公开来源。">
          <textarea
            rows={3}
            value={note}
            maxLength={500}
            onChange={(e) => setNote(e.target.value)}
            placeholder="涉及哪个主体、哪个地区？原文证据是什么？哪些疑点已排除？"
          />
        </Field>
        {['D', 'E'].includes(grade) && <p className="warning">将暂停本岗位的备稿和投递。</p>}
      </div>
    </Modal>
  )
}

export function RiskPanel({ job }: { job: Job }) {
  const desk = useDesk()
  const [editing, edit] = useState(false)
  const data = job.risk as Assessment | undefined
  if (!data) return null
  const blocked = ['D', 'E'].includes(data.grade)
  return (
    <article className="card risk-panel">
      <Section title="招聘风险审查">
        <Button small icon={ShieldCheck} onClick={() => edit(true)} disabled={!isOpen(job)}>
          本人复核
        </Button>
      </Section>
      <div className="row wrap-row">
        <Badge
          color={blocked ? 'red' : data.grade === 'C' ? 'orange' : data.grade === 'unknown' ? 'grey' : 'blue'}
        >
          {grades[data.grade] ? data.grade + ' · ' + grades[data.grade] : '资料待核'}
        </Badge>
        {data.platform && <Badge color="purple">招聘软件专项</Badge>}
        {data.abroad && <Badge color="purple">派驻专项</Badge>}
        {data.stale && <Badge color="orange">旧结论已失效</Badge>}
        {data.review && <small>{stamp(data.review.at)} 复核</small>}
      </div>
      <p>{data.reason}</p>
      {blocked && <strong className="warning">已暂停备稿和投递</strong>}
      {data.reports.map((text, i) => (
        <p key={i} className="risk-report">
          本人举报 · {text || '未补充说明'}
        </p>
      ))}
      {data.notices.map((item) => (
        <div className="risk-report" key={item.id}>
          <strong>{item.why}</strong>
          <p>{item.text}</p>
          <Button small icon={ArrowUpRight} onClick={() => desk.call('research_open', { id: item.id })}>
            {item.host} · {item.published || '日期未知'}
          </Button>
        </div>
      ))}
      <details>
        <summary>
          核查清单 · {data.sites} 个网站 · 去重后 {data.events} 份摘要 · 近 180 天 {data.recent} 份
        </summary>
        <ul>
          {data.checks.map((c) => (
            <li key={c}>
              {data.review?.checked.includes(c) ? '已核对 · ' : ''}
              {c}
            </li>
          ))}
        </ul>
        <small>
          只统计本岗位的调查来源。相同摘要合并计数，转载和个人反馈仍要对照原文。隐形院校门槛仅作提醒。
        </small>
      </details>
      {editing && <Review key={job.id + data.basis} job={job} data={data} close={() => edit(false)} />}
    </article>
  )
}
