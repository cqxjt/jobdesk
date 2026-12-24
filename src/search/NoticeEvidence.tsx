import { EvidenceList } from './Quality'
import { locationText, type Evidence } from './qualityData'
import type { NoticeRow } from './noticeText'

export type NoticeDraft = NoticeRow & { code?: string }
type DocumentState = {
  status: 'complete' | 'review' | 'unsupported' | 'failed'
  reasons: string[]
  version: string
  source: string
}
export type NoticeProof = DocumentState & {
  company: string
  title: string
  city: string
  code: string
  jd: string
  fields: Record<string, string>
  evidence: Evidence[]
}
export type NoticeReport = DocumentState & {
  rows: NoticeProof[]
  common_requirements: string
  common_evidence: Evidence[]
  attachments: (DocumentState & { kind: string; attachment: number })[]
}
const labels = { complete: '原文可定位', review: '待核', unsupported: '格式不支持', failed: '读取失败' }

export function NoticeOverview({ report }: { report: NoticeReport }) {
  return (
    <div className="sq-detail">
      <b>
        原文核对 · {labels[report.status]} · {report.rows.length} 行
      </b>
      <small>原文定位只核对资料。编辑稿仍需本人逐行确认，岗位资格和在招状态另核。</small>
      {report.reasons.length > 0 && <p className="sq-question">{report.reasons.join(' · ')}</p>}
      {report.attachments.map((file) => (
        <small key={file.attachment}>
          附件 {file.attachment} · {file.kind.toUpperCase()} · {labels[file.status]}　
          {file.reasons.join(' · ')}
        </small>
      ))}
      {report.common_requirements && (
        <>
          <strong>公告统一要求</strong>
          <p className="sc-prose">{report.common_requirements}</p>
          <EvidenceList evidence={report.common_evidence} source={report.source} />
        </>
      )}
      <small>
        公告版本 {report.version} · {report.source}
      </small>
    </div>
  )
}

// Match only an exact reference for display. The backend re-parses the original
// for every capture and resolves the selected identity independently.
export function matchingProof(report: NoticeReport, draft: NoticeDraft) {
  return report.rows.filter(
    (row) =>
      row.title === draft.title.trim() &&
      row.company === draft.company.trim() &&
      (!draft.city.trim() || !row.city || row.city === draft.city.trim()) &&
      (!draft.code?.trim() || row.code === draft.code.trim()),
  )
}

export function RowEvidence({ report, draft }: { report: NoticeReport; draft: NoticeDraft }) {
  const matched = matchingProof(report, draft)
  if (matched.length !== 1)
    return (
      <small className="nt-warn">
        {matched.length
          ? '同名岗位无法唯一定位，请核对单位与岗位编号。' +
            matched
              .map((r) => r.code)
              .filter(Boolean)
              .join('、')
          : '未能唯一定位，请核对下方编辑稿与公告原文。此行仍待核。'}
      </small>
    )
  const row = matched[0]
  return (
    <div className="sq-detail">
      <strong>
        {[labels[row.status], row.code && '岗位编号 ' + row.code, locationText(row.evidence[0] ?? {})]
          .filter(Boolean)
          .join(' · ')}
      </strong>
      {row.reasons.length > 0 && <small className="nt-warn">{row.reasons.join(' · ')}</small>}
      <details>
        <summary>本行原文 · 与编辑稿分开</summary>
        <p className="sc-prose">{row.jd || '缺少岗位原文'}</p>
      </details>
      <EvidenceList fields={row.fields} evidence={row.evidence} source={row.source} />
    </div>
  )
}
