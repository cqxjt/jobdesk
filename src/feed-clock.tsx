import { createContext, useContext, useEffect, useState, useRef, type ReactNode } from 'react'
import { Clock3 } from 'lucide-react'
import { Button, Section, useDesk } from './shared'

type Plan = { minutes: number; next: number; sources: string }
const FeedClock = createContext<{ plan: Plan | null; select: (minutes: number) => void } | null>(null)

// Consent applies to the visible list, never to a source added later. The
// scheduler lives above navigation so changing pages does not start new clocks.
export function FeedSession({ children }: { children: ReactNode }) {
  const { desk, call, busy, task, toast } = useDesk()
  const [plan, schedule] = useState<Plan | null>(null)
  const [ticket, track] = useState('')
  const launch = useRef(false)
  const sources = JSON.stringify(desk.feeds.filter((f) => f.active).map((f) => [f.id, f.url]))
  function select(minutes: number) {
    track('')
    schedule(minutes ? { minutes, next: Date.now() + minutes * 60000, sources } : null)
  }
  useEffect(() => {
    if (plan && plan.sources !== sources) {
      select(0)
      toast('岗位来源已变，定时搜岗已关闭。')
    }
  }, [plan, sources, toast])
  useEffect(() => {
    if (!ticket || !plan || ticket !== task?.id || task.state === 'running') return
    track('')
    if (task.state !== 'done' || task.result?.run?.errors.length) {
      schedule(null)
      toast('定时搜岗已暂停，请查看运行记录后重新开启。', true)
    }
  }, [ticket, plan, task, toast])
  useEffect(() => {
    if (!plan || plan.sources !== sources || busy || task?.state === 'running') return
    const check = async () => {
      if (Date.now() < plan.next || launch.current || document.querySelector('dialog[open]')) return
      launch.current = true
      schedule({ ...plan, next: Date.now() + plan.minutes * 60000 })
      try {
        const result = await call('run', {
          online: true,
          local: false,
          scheduled_sources: JSON.parse(sources),
        })
        if (result?.task) track(result.task.id)
        else schedule(null)
      } finally {
        launch.current = false
      }
    }
    const token = setInterval(check, 10000)
    return () => clearInterval(token)
  }, [plan, busy, task, sources, call])
  return <FeedClock.Provider value={{ plan, select }}>{children}</FeedClock.Provider>
}
export function FeedSchedule() {
  const { plan, select } = useContext(FeedClock)!
  const { desk } = useDesk()
  const count = desk.feeds.filter((f) => f.active).length
  return (
    <div className="card stack">
      <Section title="定时搜岗">
        {plan && (
          <Button small onClick={() => select(0)}>
            停止定时搜岗
          </Button>
        )}
      </Section>
      <label className="row space wrap-row">
        <span className="row">
          <Clock3 size={16} />
          每次检查 {count} 个来源
        </span>
        <select
          style={{ width: 'auto' }}
          aria-label="定时搜岗频率"
          value={plan?.minutes || 0}
          disabled={!count}
          onChange={(e) => select(Number(e.target.value))}
        >
          <option value={0}>关闭</option>
          <option value={60}>每小时</option>
          <option value={240}>每 4 小时</option>
          <option value={720}>每 12 小时</option>
        </select>
      </label>
      <p>
        {plan
          ? '预计下次检查 ' +
            new Date(plan.next).toLocaleString('zh-CN', {
              month: 'numeric',
              day: 'numeric',
              hour: '2-digit',
              minute: '2-digit',
            })
          : count
            ? '选择频率后开始计时。'
            : '添加并启用公开来源后可开启。'}
      </p>
      <small>
        仅在本次解锁期间读取已启用的公开来源。变更来源、检查报错或退出后停止。只更新岗位线索，不调用模型、不生成附件、不提交。
      </small>
    </div>
  )
}
