import { useCallback, useEffect, useRef, useState } from 'react'
import { CircleAlert, CircleCheck, LoaderCircle, Square, X } from 'lucide-react'
import { rpc, type RemoteTask } from './data'
import { Button, IconButton, Modal, useDesk } from './shared'

const titles = {
  search: '官网搜岗',
  research: '企业调查',
  test: '测试连接',
  assess: '岗位评估',
  rewrite: '简历改稿',
  feeds: '联网筛选',
}

// The service owns deadlines and result commits. These requests only observe a
// specific ticket or stop that ticket. They never replay a model prompt.
export function useTask(reload: () => Promise<void>, toast: (s: string, error?: boolean) => void) {
  const [task, set] = useState<RemoteTask | null>(null)
  const [checking, setChecking] = useState(false)
  const current = useRef('')
  const finishing = useRef('')
  const misses = useRef(0)
  const watch = useCallback((t: RemoteTask | null) => {
    current.current = t?.id || ''
    finishing.current = ''
    misses.current = 0
    setChecking(false)
    set(t)
  }, [])
  const clearTask = useCallback(() => watch(null), [watch])
  const id = task?.state === 'running' ? task.id : ''
  const refresh = useCallback(
    async (ticket: string, stop: boolean) => {
      if (!ticket || current.current !== ticket || finishing.current === ticket) return
      if (stop) setChecking(true)
      try {
        const t = await rpc<RemoteTask>(stop ? 'cancel_task' : 'task_status', { id: ticket })
        if (current.current !== ticket || finishing.current === ticket || t.id !== ticket) return
        misses.current = 0
        if (t.state !== 'running') {
          finishing.current = ticket
          try {
            await reload()
          } catch {
            toast('任务已结束，刷新资料失败，请重新打开工作台核实。', true)
          }
          if (current.current !== ticket) return
        }
        set(t)
      } catch {
        if (current.current === ticket && finishing.current !== ticket) {
          if (stop) toast('未能确认停止，请再次点击停止任务。', true)
          else if (++misses.current >= 3) {
            finishing.current = ticket
            set((t) =>
              t?.id === ticket
                ? {
                    ...t,
                    state: 'failed',
                    message: '工作台连接中断，任务结果未知。请先重新打开工作台核实，避免重复发送。',
                  }
                : t,
            )
          } else
            set((t) =>
              t?.id === ticket && t.state === 'running' ? { ...t, stage: '正在重新连接工作台' } : t,
            )
        }
      } finally {
        if (stop && current.current === ticket) setChecking(false)
      }
    },
    [reload, toast],
  )
  useEffect(() => {
    if (!id) return
    let timer = 0,
      active = true
    const poll = async () => {
      await refresh(id, false)
      if (active && current.current === id && finishing.current !== id) timer = window.setTimeout(poll, 550)
    }
    timer = window.setTimeout(poll, 180)
    return () => {
      active = false
      window.clearTimeout(timer)
    }
  }, [id, refresh])
  const stopTask = () => {
    if (!checking) void refresh(id, true)
  }
  return { task, stopTask, clearTask, watch, checking }
}

function StopButton() {
  const a = useDesk()
  return (
    <Button small icon={Square} onClick={a.stopTask} disabled={a.checking}>
      {a.checking ? '正在停止' : '停止任务'}
    </Button>
  )
}

export function WaitForTask({ task: t }: { task: RemoteTask }) {
  const a = useDesk()
  return (
    <Modal
      title={titles[t.kind]}
      sub="任务在后台运行，可以继续使用其他页面。"
      footer={
        <>
          <StopButton />
          <Button kind="primary" onClick={() => a.open(null)}>
            转到后台
          </Button>
        </>
      }
    >
      <div className="stack">
        <div className="work-stage">
          <LoaderCircle className="spin" size={19} />
          <strong aria-live="polite">{t.stage}</strong>
          <span>{t.elapsed} 秒</span>
        </div>
        <p>
          {t.idle < t.limit ? '连续 ' + t.idle + ' 秒无进展会停止，' : ''}本次最长等待 {t.limit}{' '}
          秒。关闭此窗口后，仍可在页面顶部停止任务。
        </p>
        <small>
          {t.kind === 'feeds'
            ? '停止后不会导入本次读取的岗位。'
            : '停止后不采用本次回复，已发给服务商的请求无法撤回。'}
        </small>
      </div>
    </Modal>
  )
}

export function TaskStrip() {
  const a = useDesk(),
    t = a.task
  if (!t) return null
  if (t.state === 'running')
    return (
      <div className="task-strip">
        <LoaderCircle className="spin" size={16} />
        <strong>{titles[t.kind]}</strong>
        <span className="task-info">
          {t.stage} · {t.elapsed} / {t.limit} 秒
        </span>
        <StopButton />
      </div>
    )
  const done = t.state === 'done',
    run = t.result?.run,
    proposal = t.result?.proposal
  const detail =
    t.message ||
    t.result?.text ||
    (run ? '新增 ' + run.new + ' 个岗位，生成 ' + run.drafts + ' 份初稿。' : '已生成建议，原简历未变。')
  return (
    <div className={'task-outcome' + (done ? '' : ' stopped')}>
      {done ? <CircleCheck size={16} /> : <CircleAlert size={16} />}
      <strong>{titles[t.kind]}</strong>
      <span className="task-info" role="status">
        {detail}
      </span>
      {proposal && (
        <Button
          small
          onClick={() => {
            a.clearTask()
            a.open({ kind: 'proposal', id: proposal.id })
          }}
        >
          查看建议
        </Button>
      )}
      {run && (
        <Button
          small
          onClick={() => {
            a.clearTask()
            a.go({ tab: 'manager', section: 'runs' })
          }}
        >
          查看结果
        </Button>
      )}
      <IconButton title="收起任务结果" icon={X} onClick={a.clearTask} />
    </div>
  )
}
