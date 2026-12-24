import { useEffect, useRef, useState } from 'react'
import { Copy, ArrowRight, Import, CheckCircle2 } from 'lucide-react'
import { rpc, webHost, type Provider, type Round } from './data'
import { Button, Field, Modal, More, Notice, Pills, useDesk } from './shared'
import { RoundSummary } from './settings'

export function RunModes({ value }: { value: 'run' | 'search' | 'leads' }) {
  const a = useDesk()
  return (
    <Pills
      label="选择岗位来源"
      value={value}
      items={[
        ['run', '本机筛选'],
        ['search', '模型检索'],
        ['leads', '粘贴岗位'],
      ]}
      change={(next) => {
        if (a.busy || next === value) return
        a.open(
          next === 'search'
            ? { kind: 'prompt', purpose: 'search' }
            : next === 'leads'
              ? { kind: 'leads' }
              : { kind: 'run' },
        )
      }}
    />
  )
}
export function providerLabel(p: Provider) {
  const name = p.kind === 'codex' ? '本机 Codex' : p.name || p.model
  return name + (p.model && p.model !== name ? ' · ' + p.model : '')
}
export function ModelChoice({
  profile,
  change,
  search,
  disabled,
}: {
  profile: string
  change: (id: string) => void
  search: boolean
  disabled: boolean
}) {
  const a = useDesk(),
    d = a.desk
  const p = d.providers.find((entry) => entry.id === profile)
  const preferred = search ? d.search_profile : d.provider.id
  const label = search ? '搜岗模型' : '本次使用的模型'
  return (
    <div className="model-panel">
      <div className="space wrap-row">
        <strong>{label}</strong>
        <More page={{ tab: 'manager', section: 'models' }}>
          {d.providers.length === 1 ? '接入其他模型' : '管理模型'}
        </More>
      </div>
      <select
        aria-label={label}
        value={profile}
        onChange={(e) => change(e.currentTarget.value)}
        disabled={disabled}
      >
        {d.providers.map((entry) => {
          const unavailable = search && !entry.web_search
          const repeat = d.providers.some(
            (other) => entry.id !== other.id && providerLabel(other) === providerLabel(entry),
          )
          return (
            <option key={entry.id} value={entry.id} disabled={unavailable}>
              {providerLabel(entry)}
              {repeat ? ' · ' + entry.base + ' · ' + entry.id.slice(0, 6) : ''}
              {unavailable
                ? '（仅评估和改稿）'
                : entry.id === preferred
                  ? search
                    ? '（搜岗首选）'
                    : '（默认）'
                  : ''}
            </option>
          )
        })}
      </select>
      {p && (
        <div className="row wrap-row">
          <small className="grow">
            {p.kind === 'codex'
              ? d.providers.length === 1
                ? '使用本机登录。想换模型可接入兼容接口，没有 API 时可选“粘贴岗位”。'
                : '使用本机 Codex 的已登录账户。'
              : webHost(p.base) +
                ' · ' +
                (p.web_search ? '由接口自行联网，结果需要核实。' : '仅处理你确认的文字。')}
          </small>
          {search && preferred !== profile && (
            <Button
              kind="text"
              small
              disabled={disabled || a.task?.state === 'running'}
              onClick={() =>
                a.call('search_provider', { profile }, '已设为搜岗首选，评估和改稿的默认模型未改变。')
              }
            >
              设为搜岗首选
            </Button>
          )}
        </div>
      )}
    </div>
  )
}

type Check = { sig: string; rows: { company: string; title: string; city: string; source: string }[] }
export function LeadTransfer() {
  const a = useDesk()
  const [text, write] = useState('')
  const [instructions, load] = useState('')
  const [preview, setPreview] = useState<Check>()
  const [error, fail] = useState('')
  const [busy, checking] = useState(false)
  const [round, finish] = useState<Round>()
  const ref = useRef<HTMLTextAreaElement>(null)
  useEffect(() => {
    let closed = false
    rpc<{ text: string }>('handoff_prompt')
      .then((v) => {
        if (!closed) load(v.text)
      })
      .catch(() => {
        if (!closed) fail('暂时无法生成搜岗要求，已有岗位仍可粘贴。')
      })
    return () => {
      closed = true
    }
  }, [])
  async function copy() {
    if (!instructions) return
    try {
      await navigator.clipboard.writeText(instructions)
      a.toast('搜岗要求已复制，请粘贴到你选择的聊天软件。')
    } catch {
      ref.current?.select()
      a.toast('已选中搜岗要求，按 Ctrl+C 复制。')
    }
  }
  async function validate() {
    checking(true)
    fail('')
    try {
      setPreview(await rpc<Check>('lead_preview', { text }))
    } catch (e) {
      fail(typeof e === 'string' ? e : '岗位格式有误，请检查返回的列表。')
    } finally {
      checking(false)
    }
  }
  async function submit() {
    if (!preview) return
    const v = await a.call('lead_import', { text, sig: preview.sig })
    if (v?.run) finish(v.run)
  }
  const disabled = busy || !!a.busy
  return (
    <Modal
      wide
      title={round ? '导入结果' : '粘贴岗位'}
      sub={round ? '请逐项核实岗位来源。' : '适合只有聊天窗口、没有 API 的模型。工作台不代发消息。'}
      footer={
        <>
          <Button
            disabled={disabled}
            onClick={() => (preview && !round ? setPreview(undefined) : a.open(null))}
          >
            {round ? '关闭' : preview ? '返回编辑' : '取消'}
          </Button>
          {round ? (
            <Button kind="primary" onClick={() => a.go({ tab: 'jobs', scope: 'all', selected: round.id })}>
              查看本次线索
            </Button>
          ) : preview ? (
            <Button icon={Import} kind="primary" disabled={disabled} onClick={submit}>
              确认导入并筛选
            </Button>
          ) : (
            <Button icon={ArrowRight} kind="primary" disabled={!text.trim() || disabled} onClick={validate}>
              检查岗位列表
            </Button>
          )}
        </>
      }
    >
      {round ? (
        <RoundSummary run={round} />
      ) : (
        <div className="stack">
          {!preview && <RunModes value="leads" />}
          {preview ? (
            <>
              <div className="row">
                <CheckCircle2 size={17} />
                <b>识别出 {preview.rows.length} 条线索</b>
              </div>
              <Notice>只录入公开岗位信息。重复岗位会跳过，新岗位的来源和资格均待核实。</Notice>
              {preview.rows.map((row, i) => (
                <div key={i} className="stack-item">
                  <strong>
                    {row.company} · {row.title}
                  </strong>
                  <p className="prose">
                    {row.city || '地点待核实'}　{row.source}
                  </p>
                </div>
              ))}
            </>
          ) : (
            <>
              <div className="model-panel">
                <div className="space wrap-row">
                  <strong>1　核对要求，复制到其他聊天软件</strong>
                  <Button icon={Copy} small disabled={!instructions} onClick={copy}>
                    复制搜岗要求
                  </Button>
                </div>
                <textarea rows={4} readOnly aria-label="搜岗要求" value={instructions} ref={ref} />
                <small>包含求职偏好、学历和专业。复制前请自行检查，已有岗位列表可直接跳到第二步。</small>
              </div>
              <Field
                label="2　粘贴模型返回的 JSON 数组"
                help="每次 1 至 40 条，最多 1 MB。不要粘贴简历、联系方式、密钥或登录链接。"
              >
                <textarea
                  rows={5}
                  value={text}
                  maxLength={1048576}
                  disabled={disabled}
                  placeholder={
                    '[{"company":"示例企业","title":"产品运营","city":"重庆","jd":"专业不限，接受应届","source":"https://example.org/jobs/1"}]'
                  }
                  onChange={(e) => {
                    write(e.currentTarget.value)
                    fail('')
                  }}
                />
              </Field>
              {error && <Notice variant="warn">{error}</Notice>}
            </>
          )}
        </div>
      )}
    </Modal>
  )
}
