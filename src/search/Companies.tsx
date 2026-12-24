import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Building2, RefreshCw, RotateCcw, Trash2 } from 'lucide-react'
import { rpc } from '../data'
import { Button, CheckBox, Field, Modal, Notice, SearchBox, Spinner, useDesk } from '../shared'
import './companies.css'

const phases = {
  priority: '重点',
  active: '常规',
  observe: '观察',
  sleep: '休眠',
  cooldown: '被拒冷却',
  excluded: '排除',
  blocked: '黑名单',
  archive: '归档',
}
type Phase = keyof typeof phases
const cadence: Partial<Record<Phase, string>> = {
  priority: '每 6 小时',
  active: '每天',
  observe: '每周',
  sleep: '每 30 天',
}
type Source = {
  id: string
  url: string
  adapter: string
  category: string
  state: string
  enabled: boolean
  verified: boolean
  hours: number
  minimum: number
  lastComplete: string
  lastJob: string
  lastMatch: string
  jobs: number
  exclusive: number
}
type Company = {
  id: string
  name: string
  phase: Phase
  reason: string
  until: string
  expired: boolean
  sources: Source[]
}
type Catalog = { items: Company[]; removed: string[] }
type Edit =
  | { kind: 'change'; company?: Company; restore?: boolean; suggestedName?: string }
  | { kind: 'remove'; company: Company; source: Source }
  | { kind: 'release'; id: string }
type Change = {
  phase: Phase | 'delete'
  id?: string
  name?: string
  reason?: string
  days?: number
  confirm?: boolean
}
type Result = { affected: number; removedJobs?: number; released?: boolean }
const pageSize = 20
const paused = (c: Company) => !cadence[c.phase] && !c.expired
const interval = (n: number) =>
  n === 24 ? '每天' : n === 168 ? '每周' : n === 720 ? '每 30 天' : '每 ' + n + ' 小时'
const message = (error: unknown) =>
  typeof error === 'string' ? error : error instanceof Error ? error.message : '请重新读取企业管理记录。'

function Editor({
  edit,
  busy,
  error,
  save,
  close,
}: {
  edit: Edit
  busy: boolean
  error: string
  save: (change: Change) => void
  close: () => void
}) {
  const company = edit.kind === 'change' ? edit.company : undefined
  const restore = edit.kind === 'change' && edit.restore
  const [phase, setPhase] = useState<Phase>(restore ? 'active' : (company?.phase ?? 'excluded'))
  const [reason, setReason] = useState(restore ? '' : (company?.reason ?? ''))
  const [name, setName] = useState(company?.name ?? (edit.kind === 'change' ? edit.suggestedName : '') ?? '')
  const [days, setDays] = useState('90')
  const [confirmed, setConfirmed] = useState(false)
  const invalidDays =
    phase === 'cooldown' && (!Number.isInteger(Number(days)) || Number(days) < 1 || Number(days) > 3650)
  const remove = edit.kind === 'remove'
  const release = edit.kind === 'release'
  const title = remove
    ? '确认删除此入口'
    : release
      ? '解除防重限制'
      : restore
        ? '恢复企业'
        : company
          ? '调整企业'
          : '按名称排除企业'
  const submit = () => {
    if (edit.kind === 'remove') {
      if (confirmed) save({ phase: 'delete', id: edit.source.id, confirm: true })
    } else if (edit.kind === 'release') {
      save({ phase: 'active', id: edit.id })
    } else {
      save({
        ...(company?.id ? { id: company.id } : { name: name.trim() }),
        phase,
        reason: reason.trim(),
        ...(phase === 'cooldown' ? { days: Number(days) } : {}),
      })
    }
  }
  return (
    <Modal
      title={title}
      close={close}
      footer={
        <>
          <Button disabled={busy} onClick={close}>
            取消
          </Button>
          <Button
            kind={remove ? 'sc-company-danger' : 'primary'}
            disabled={
              busy || (remove && !confirmed) || (edit.kind === 'change' && (!name.trim() || invalidDays))
            }
            onClick={submit}
          >
            {busy
              ? '处理中…'
              : remove
                ? '确认删除'
                : release
                  ? '确认解除'
                  : restore
                    ? '确认恢复'
                    : '保存调整'}
          </Button>
        </>
      }
    >
      <div className="sc-company-form">
        {edit.kind === 'remove' ? (
          <>
            <strong>
              {edit.company.name} · {edit.source.adapter}
            </strong>
            <small className="sc-company-url">{edit.source.url}</small>
            <Notice variant="warn">
              将删除这个入口和它独有的 {edit.source.exclusive} 条搜索缓存。
              其他来源、共享岗位、正式岗位及历史版本都会保留。
            </Notice>
            <p>删除后只能重新登记。防重记录只保留哈希，删除最后一个入口后，同名企业也会被拦截。</p>
            <CheckBox checked={confirmed} disabled={busy} onChange={(e) => setConfirmed(e.target.checked)}>
              我已核对网址，确认删除这个入口及独有缓存
            </CheckBox>
          </>
        ) : edit.kind === 'release' ? (
          <>
            <small className="sc-company-url">入口哈希 {edit.id}</small>
            <p>解除后允许重新登记。已删除的来源和缓存无法还原，也不会自动开启采集。</p>
          </>
        ) : (
          <>
            {company ? (
              <strong>
                {company.name} · {company.sources.length ? company.sources.length + ' 个入口' : '按名称管理'}
              </strong>
            ) : (
              <Field label="企业全称" help="也适用于招聘软件里的雇主。同名企业的全部入口和岗位都会受影响。">
                <input
                  maxLength={120}
                  value={name}
                  disabled={busy}
                  onChange={(e) => setName(e.target.value)}
                  placeholder="填写页面上的企业名称"
                />
              </Field>
            )}
            {restore ? (
              <Notice>解除限制并恢复常规管理。需要定时检查时，请重新核对来源并开启计划。</Notice>
            ) : (
              <>
                <Field label="管理方式">
                  <select value={phase} disabled={busy} onChange={(e) => setPhase(e.target.value as Phase)}>
                    {(Object.keys(phases) as Phase[])
                      .filter((p) => company?.sources.length || !cadence[p])
                      .map((p) => (
                        <option key={p} value={p}>
                          {phases[p]}
                          {cadence[p] && ' · ' + cadence[p]}
                        </option>
                      ))}
                  </select>
                </Field>
                {phase === 'cooldown' && (
                  <Field
                    label="冷却天数"
                    help="从保存时重新计算，默认 90 天。到期后可重新查看，定时计划保持关闭。"
                  >
                    <input
                      type="number"
                      min={1}
                      max={3650}
                      step={1}
                      value={days}
                      disabled={busy}
                      onChange={(e) => setDays(e.target.value)}
                    />
                  </Field>
                )}
                <Field label="原因（选填）">
                  <input
                    maxLength={240}
                    value={reason}
                    disabled={busy}
                    onChange={(e) => setReason(e.target.value)}
                    placeholder="如招聘周期结束、已收到拒信"
                  />
                </Field>
                <Notice variant={cadence[phase] ? 'info' : 'warn'}>
                  {cadence[phase]
                    ? '同名入口一起调整。只更新间隔，不会自动开启计划。'
                    : '暂停同名入口的采集和定时，隐藏搜索结果，拦截再次导入。已有岗位和历史保留，可随时解除。'}
                </Notice>
              </>
            )}
          </>
        )}
        <small>保存会暂停当前采集并关闭本次定时。请重新核对范围后再开启。</small>
        {error && (
          <div role="alert">
            <Notice variant="warn">{error}</Notice>
          </div>
        )}
      </div>
    </Modal>
  )
}

export function Companies({ refresh }: { refresh: () => void }) {
  const { page: route, call } = useDesk()
  const [data, setData] = useState<Catalog>()
  const [edit, setEdit] = useState<Edit>()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [notice, setNotice] = useState('')
  const [query, setQuery] = useState(route.companyQuery ?? '')
  const [filter, setFilter] = useState('')
  const [page, setPage] = useState(0)
  const serial = useRef(0)
  const saving = useRef(false)

  const reload = useCallback(async () => {
    const seq = ++serial.current
    setBusy(true)
    setError('')
    try {
      const rows = await rpc<Catalog>('search_companies')
      if (seq === serial.current) setData(rows)
    } catch (e) {
      if (seq === serial.current) {
        setData(undefined)
        setError(message(e))
      }
    } finally {
      if (seq === serial.current) setBusy(false)
    }
  }, [])
  useEffect(() => {
    void reload()
    return () => {
      ++serial.current
    }
  }, [reload])

  async function save(change: Change) {
    if (saving.current || busy) return
    saving.current = true
    setBusy(true)
    setError('')
    setNotice('')
    const seq = serial.current
    try {
      const result = await call('search_lifecycle', change) as Result | undefined
      if (!result) {
        setError('企业设置未确认保存，请核对工作台提示并刷新名单。')
        return
      }
      refresh()
      if (seq !== serial.current) return
      setEdit(undefined)
      setNotice(
        change.phase === 'delete'
          ? '已删除入口和 ' + result.removedJobs + ' 条独有缓存。防重编号 ' + change.id?.slice(0, 12)
          : result.released
            ? '已解除防重限制，可重新登记入口。'
            : result.affected
              ? '已更新 ' + result.affected + ' 个入口，本次定时已关闭。'
              : '已更新企业名称规则。',
      )
      await reload()
    } catch (e) {
      if (seq === serial.current) setError(message(e))
    } finally {
      saving.current = false
      if (seq === serial.current) setBusy(false)
    }
  }

  const items = data?.items ?? []
  const visible = useMemo(() => {
    const needle = query.trim().toLowerCase()
    return items
      .filter(
        (c) =>
          (!filter || (filter === 'paused' ? paused(c) : c.phase === filter)) &&
          [c.name, c.reason, ...c.sources.flatMap((s) => [s.adapter, s.url, s.category])]
            .join(' ')
            .toLowerCase()
            .includes(needle),
      )
      .sort(
        (a, b) =>
          Number(b.phase === 'priority') - Number(a.phase === 'priority') ||
          a.name.localeCompare(b.name, 'zh-CN'),
      )
  }, [items, query, filter])
  const pages = Math.max(1, Math.ceil(visible.length / pageSize))
  const current = Math.min(page, pages - 1)
  return (
    <section className="card sc-panel sc-companies" aria-label="企业管理" aria-busy={busy}>
      <div className="sc-company-line">
        <h2>企业名单</h2>
        <small className="grow">
          {items.length} 家 · 暂停 {items.filter(paused).length} 家
        </small>
        <Button small icon={RefreshCw} disabled={busy} onClick={() => void reload()}>
          刷新
        </Button>
        <Button small icon={Building2} disabled={busy || !data} onClick={() => setEdit({
          kind: 'change', suggestedName: query === route.companyQuery ? route.companyQuery : undefined,
        })}>
          按名称排除
        </Button>
      </div>
      <small>
        按入口记录完整清单。连续 30 天无匹配改为每周查，90 天无岗改为每 30 天查，重新匹配后恢复原间隔。
      </small>
      <div className="sc-company-line sc-company-search">
        <SearchBox
          hint="搜索企业、网址、分类或原因"
          value={query}
          onChange={(s) => {
            setQuery(s)
            setPage(0)
          }}
        />
        <select
          aria-label="筛选企业状态"
          value={filter}
          onChange={(e) => {
            setFilter(e.target.value)
            setPage(0)
          }}
        >
          <option value="">全部状态</option>
          <option value="paused">所有暂停企业</option>
          {Object.entries(phases).map(([key, label]) => (
            <option key={key} value={key}>
              {label}
            </option>
          ))}
        </select>
      </div>
      {error && !edit && (
        <div role="alert">
          <Notice variant="warn">{error}</Notice>
        </div>
      )}
      {notice && (
        <div role="status">
          <Notice>{notice}</Notice>
        </div>
      )}
      {!data && busy && <Spinner text="正在读取企业记录" />}
      {data && visible.length === 0 && <p className="muted">没有符合当前条件的企业。</p>}
      {visible.slice(current * pageSize, (current + 1) * pageSize).map((c) => {
        const enabled = c.sources.filter((s) => s.enabled).length
        const cadenceLabel = [...new Set(c.sources.map((s) => interval(s.hours)))].join('、')
        return (
          <article className="sc-company-row" key={c.id || c.name}>
            <div className="sc-company-line">
              <strong className="sc-company-name">{c.name}</strong>
              <span className={'sc-company-phase' + (paused(c) ? ' paused' : '')}>
                {c.expired ? '冷却到期' : phases[c.phase]}
              </span>
              <small className="sc-company-summary">
                {paused(c)
                  ? c.until
                    ? '截至 ' + c.until
                    : '可随时解除'
                  : c.sources.length
                    ? cadenceLabel + ' · ' + (enabled ? enabled + ' 个已设计划' : '未开定时')
                    : '仅按名称'}
              </small>
              {(paused(c) || c.expired) && (
                <Button
                  small
                  kind="soft"
                  disabled={busy}
                  aria-label={'恢复' + c.name}
                  onClick={() => setEdit({ kind: 'change', company: c, restore: true })}
                >
                  恢复
                </Button>
              )}
              <Button
                small
                disabled={busy}
                aria-label={'调整' + c.name}
                onClick={() => setEdit({ kind: 'change', company: c })}
              >
                调整
              </Button>
            </div>
            {c.reason && <small>原因 · {c.reason}</small>}
            {c.sources.length === 0 ? (
              <small>仅按雇主名称管理</small>
            ) : (
              <details>
                <summary>{c.sources.length} 个入口 · 查看记录与删除</summary>
                {c.sources.map((s) => (
                  <div className="sc-company-source" key={s.id}>
                    <div>
                      <strong>{s.adapter}</strong> · {s.category} · {s.jobs} 条缓存 ·{' '}
                      {s.state === 'candidate'
                        ? '待核入口'
                        : !s.verified
                          ? '未验证'
                          : s.enabled
                            ? '计划已设'
                            : '定时关闭'}{' '}
                      · {interval(s.hours)}
                      {s.minimum > 0 && (
                        <span className="sc-company-auto">
                          {' '}
                          · {s.minimum === 720 ? '90 天无岗' : '30 天无匹配'}
                        </span>
                      )}
                      <small className="sc-company-url">{s.url}</small>
                      <small>
                        最近完整检查 {s.lastComplete || '暂无'} · 有岗 {s.lastJob || '暂无'} · 匹配{' '}
                        {s.lastMatch || '暂无'}
                      </small>
                    </div>
                    <Button
                      small
                      kind="text"
                      icon={Trash2}
                      disabled={busy}
                      aria-label={'删除入口 ' + s.url}
                      onClick={() => setEdit({ kind: 'remove', company: c, source: s })}
                    >
                      删除入口
                    </Button>
                  </div>
                ))}
              </details>
            )}
          </article>
        )
      })}
      {visible.length > 0 && (
        <div className="sc-company-line sc-company-nav">
          <small className="grow">
            {visible.length} 家 · 第 {current + 1} / {pages} 页
          </small>
          <Button small disabled={!current} onClick={() => setPage(current - 1)}>
            上一页
          </Button>
          <Button small disabled={current + 1 >= pages} onClick={() => setPage(current + 1)}>
            下一页
          </Button>
        </div>
      )}
      {!!data?.removed.length && (
        <details className="sc-company-removed">
          <summary>已删除入口的防重记录 · {data.removed.length}</summary>
          {data.removed.map((id) => (
            <div className="sc-company-line" key={id}>
              <small className="grow sc-company-url">入口哈希 {id}</small>
              <Button small icon={RotateCcw} disabled={busy} onClick={() => setEdit({ kind: 'release', id })}>
                解除防重
              </Button>
            </div>
          ))}
        </details>
      )}
      {edit && (
        <Editor
          edit={edit}
          busy={busy}
          error={error}
          save={save}
          close={() => {
            if (!saving.current) {
              setEdit(undefined)
              setError('')
            }
          }}
        />
      )}
    </section>
  )
}
