import { useEffect, useState } from 'react'
import { RotateCw } from 'lucide-react'
import { rpc } from '../data'
import { Badge, Button, Notice, Section } from '../shared'
import './module-activity.css'

type Change = { seq: number; modules: string[]; kind: string }
type Worker = {
  id: string
  limit: number
  running: number
  waiting: number
  finished: number
}
type Report = {
  storage: number
  revision: number
  feed: {
    events: Change[]
    latest: number
    next: number
    more: boolean
    reset: boolean
  }
  workers: { limit: number; lanes: Worker[] }
}
const names: Record<string, string> = {
  core: '核心',
  M01: '搜索',
  M02: '岗位库',
  M03: '分析',
  M04: '材料',
  M05: '投递',
  M06: '跟踪',
}
const laneNames: Record<string, string> = {
  search: '公开采集',
  model: '模型请求',
  analysis: '本地分析',
  document: '文档处理',
  browser: '只读回执校验',
}
const eventNames: Record<string, string> = {
  created: '初始化',
  migrated: '迁移完成',
  updated: '资料更新',
  restored: '备份恢复',
  sources_changed: '来源更新',
  catalog_changed: '公开岗位更新',
}

export function ModuleActivity() {
  const [report, setReport] = useState<Report>()
  const [events, setEvents] = useState<Change[]>([])
  const [problem, setProblem] = useState(false)
  const [nonce, setNonce] = useState(0)
  useEffect(() => {
    let stopped = false,
      timer: number | undefined,
      cursor: number | undefined
    async function read() {
      let delay = 4000
      try {
        if (document.hidden) return
        const update = await rpc<Report>('module_status', cursor === undefined ? {} : { after: cursor })
        if (stopped) return
        setProblem(false)
        if (update.feed.reset) {
          cursor = undefined
          setEvents([])
          delay = 50
          return
        }
        const fresh = cursor === undefined
        setReport(update)
        setEvents((rows) => [...(fresh ? [] : rows), ...update.feed.events].slice(-6))
        cursor = update.feed.next
        if (update.feed.more) delay = 100
      } catch {
        if (!stopped) setProblem(true)
        delay = 12000
      } finally {
        if (!stopped) timer = window.setTimeout(read, delay)
      }
    }
    void read()
    return () => {
      stopped = true
      window.clearTimeout(timer)
    }
  }, [nonce])
  const running = report?.workers.lanes.reduce((n, x) => n + x.running, 0) ?? 0
  return (
    <section className="card stack module-activity">
      <Section title="模块运行情况">
        <Button small kind="text" icon={RotateCw} onClick={() => setNonce((n) => n + 1)}>
          刷新状态
        </Button>
      </Section>
      {problem ? (
        <Notice>暂时无法读取运行情况，请稍后刷新。</Notice>
      ) : !report ? (
        <small>读取本机状态…</small>
      ) : (
        <>
          <div className="row">
            <Badge color={running ? 'blue' : 'grey'}>
              {running ? '运行中 ' + running + ' / ' + report.workers.limit : '当前空闲'}
            </Badge>
            <small>
              存储 v{report.storage} · 资料版本 {report.revision} · 最多并行 {report.workers.limit} 项
            </small>
          </div>
          <div className="module-columns">
            <table aria-label="本次启动的任务统计">
              <thead>
                <tr>
                  <th>任务类型</th>
                  <th>运行 / 上限</th>
                  <th>排队</th>
                  <th>已结束</th>
                </tr>
              </thead>
              <tbody>
                {report.workers.lanes.map((w) => (
                  <tr key={w.id}>
                    <td>{laneNames[w.id] ?? w.id}</td>
                    <td>
                      {w.running} / {w.limit}
                    </td>
                    <td>{w.waiting}</td>
                    <td>{w.finished}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            <div className="module-history">
              <h3>最近的模块变更</h3>
              {events.length === 0 ? (
                <small>暂无记录</small>
              ) : (
                [...events].reverse().map((x) => (
                  <div className="module-change" key={x.seq}>
                    <small>#{x.seq}</small>
                    <b>{eventNames[x.kind] ?? '数据更新'}</b>
                    <span>{x.modules.map((m) => names[m] ?? m).join('、')}</span>
                  </div>
                ))
              )}
            </div>
          </div>
          <small>
            统计从本次启动开始，已结束包含失败和取消。只读回执校验仅检查格式和范围，不访问招聘平台。
          </small>
        </>
      )}
    </section>
  )
}
