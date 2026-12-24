import { useRef, useState } from 'react'
import { useDesk } from '../shared'
import { CompanyExit } from './Quality'
import './Screening.css'

type Action = 'dismiss' | 'reject' | 'restore'
type Evidence = { kind: string; field: string; text: string }
export type ScreeningReport = {
  level: 'hard' | 'review' | 'potential'
  label: string
  hard: Evidence[]
  preferred: Evidence[]
  watch: Evidence[]
  salary: { label: string; text: string }
}

const fields: Record<string, string> = { jd: '原文', title: '标题', notes: '备注' }

function EvidenceRows({ title, rows }: { title: string; rows?: Evidence[] }) {
  if (!rows?.length) return null
  return (
    <div className="screen-proof">
      <strong>{title}</strong>
      <div>
        {rows.map((row, i) => (
          <p key={i}>
            <span>
              {row.kind} · {fields[row.field] || '原文'}
            </span>
            <q>{row.text}</q>
          </p>
        ))}
      </div>
    </div>
  )
}

type ScreeningItem = {
  id: string
  company: string
  version: number
  expired?: boolean
  decision?: string
  screening?: ScreeningReport
}

export function Screening({ item, refresh }: { item: ScreeningItem; refresh: () => void }) {
  const { call } = useDesk()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const sending = useRef(false)
  const report = item.screening
  const exited = item.decision === 'dismiss' || item.decision === 'reject'

  async function decide(action: Action) {
    if (sending.current) return
    sending.current = true
    setBusy(true)
    setError('')
    try {
      const saved = await call('search_decision', { id: item.id, version: item.version, action })
      if (!saved) {
        setError('决定未保存，请核对最新岗位版本后再试。')
        return
      }
      refresh()
    } catch (e) {
      setError(typeof e === 'string' ? e : '操作未完成，请刷新岗位后重试。')
    } finally {
      sending.current = false
      setBusy(false)
    }
  }

  return (
    <section className="sc-screening" aria-label="单岗初筛" aria-busy={busy}>
      <header>
        <strong>本地初筛</strong>
        {item.expired ? (
          <b>已截止，暂停入库</b>
        ) : (
          <span data-level={report?.level}>{report?.label || '待核条件'}</span>
        )}
        {exited && <b>{item.decision === 'dismiss' ? '已忽略' : '已标为未通过'}</b>}
      </header>
      <EvidenceRows title="硬性限制" rows={report?.hard} />
      <EvidenceRows title="优先条件" rows={report?.preferred} />
      <EvidenceRows title="需要核实" rows={report?.watch} />
      <div className="screen-proof">
        <strong>薪资</strong>
        <p>
          <span>{report?.salary?.label || '固定底薪待核'}</span>
          {report?.salary?.text && <q>{report.salary.text}</q>}
        </p>
      </div>
      <small>初筛供对照。优先项与硬要求分开核对，初筛通过仍需核实原文和在招状态。</small>
      <footer>
        <small>单岗决定只影响当前版本，可在「已退出」恢复。不会改变投递记录或屏蔽全公司。</small>
        {exited ? (
          <button type="button" disabled={busy} onClick={() => decide('restore')}>
            恢复此岗
          </button>
        ) : (
          <>
            <button type="button" disabled={busy} onClick={() => decide('dismiss')}>
              忽略此岗
            </button>
            <button type="button" disabled={busy} onClick={() => decide('reject')}>
              已投未通过
            </button>
          </>
        )}
      </footer>
      <div><CompanyExit company={item.company} /></div>
      {error && <p role="alert">{error}</p>}
    </section>
  )
}
