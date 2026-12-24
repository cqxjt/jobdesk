import { useEffect, useRef, useState } from 'react'
import { FileJson, RefreshCw, RotateCcw } from 'lucide-react'
import { rpc } from '../data'
import { Button } from '../shared'
import example from '../../extensions/source-packs/example.json?raw'
import './packs.css'

type Pack = {
  id: string
  name: string
  version: string
  count: number
  installed: boolean
  enabled: boolean
  builtin: boolean
  revision: string | null
  currentVersion: string | null
  previousVersion: string | null
  bundledVersion: string | null
}
type SourceFields = { name: string; url: string; category: string; tags: string }
type Candidate = SourceFields & { id: string; adapter: string; known: boolean; blocked: boolean }
type Catalog = { packs: Pack[]; id: string; items: Candidate[] }
type Preview = { pack: Pack; items: Candidate[]; raw: string }
type Decision = 'remove' | 'rollback' | 'review'
const limit = 100
const categories = ['企业', '国资委', '央国企', '科技中小企业']
const labels = (s: Candidate) => s.tags.split(/[\s,，、|]+/).filter(Boolean)
const call = <T,>(action: string, fields: Record<string, unknown> = {}) =>
  rpc<T>('search_packs', { action, ...fields })

function newer(next: string | null, current: string | null) {
  if (!next || !current) return false
  const a = next.split('.').map(Number)
  const b = current.split('.').map(Number)
  const index = a.findIndex((n, i) => n !== b[i])
  return index !== -1 && a[index] > b[index]
}

export function Packs({ refresh }: { refresh: () => void }) {
  const [data, setData] = useState<Catalog>()
  const [preview, setPreview] = useState<Preview>()
  const [editor, setEditor] = useState(false)
  const [raw, setRaw] = useState('')
  const [decision, setDecision] = useState<Decision>()
  const [selected, setSelected] = useState<string[]>([])
  const [query, setQuery] = useState('')
  const [category, setCategory] = useState('')
  const [tag, setTag] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [notice, setNotice] = useState('')
  const lock = useRef(false)
  const active = useRef(false)

  function reset() {
    setSelected([])
    setDecision(undefined)
    setCategory('')
    setQuery('')
    setTag('')
    setPreview(undefined)
  }

  async function run(work: () => Promise<void>) {
    if (lock.current) return
    lock.current = true
    setBusy(true)
    setError('')
    setNotice('')
    try {
      await work()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      lock.current = false
      setBusy(false)
    }
  }

  function load(id?: string) {
    return run(async () => {
      const next = await call<Catalog>('list', id ? { id } : {})
      reset()
      setData(next)
    })
  }

  useEffect(() => {
    active.current = true
    void load()
    return () => {
      active.current = false
    }
  }, [])

  const pack = preview?.pack ?? data?.packs.find((p) => p.id === data?.id)
  const items = preview?.items ?? data?.items ?? []
  const groups = [...new Set([...categories, ...items.map((s) => s.category)])]
  const tags = [...new Set(items.flatMap(labels))].sort((a, b) => a.localeCompare(b, 'zh-CN'))
  const chosen = new Set(selected)
  const review = decision === 'review'
  const canChoose = !preview && !!pack?.enabled && !decision
  const needle = query.trim().toLowerCase()
  const shown = items.filter((s) =>
    review
      ? chosen.has(s.id)
      : (!category || s.category === category) &&
        (!tag || labels(s).includes(tag)) &&
        [s.name, s.category, s.tags, s.url, s.adapter].join(' ').toLowerCase().includes(needle),
  )
  const available = shown.filter((s) => !s.known && !s.blocked && !chosen.has(s.id))
  const more = Math.min(limit - selected.length, available.length)
  const updating = !!preview && !!pack?.installed
  const canUpdate = newer(pack?.version ?? null, pack?.currentVersion ?? null)

  function change(action: 'install' | 'update' | 'disable' | 'enable' | 'remove' | 'rollback') {
    if (!pack) return
    const message = {
      install: '来源包已安装，请勾选并核对入口。',
      update: '来源包已更新，保留上一个版本。',
      disable: '来源包已停用，已登记来源和定时计划保持不变。',
      enable: '可从此包选择入口，未开启采集。',
      remove: '已移除安装记录和上一个版本，已登记来源保持不变。',
      rollback: '已回滚来源包，已登记来源保持不变。',
    }
    void run(async () => {
      const next = await call<Catalog>(action, {
        id: pack.id,
        revision: pack.revision,
        ...(preview ? { pack: preview.raw } : {}),
      })
      reset()
      setData(next)
      setEditor(false)
      setRaw('')
      setNotice(message[action])
      refresh()
    })
  }

  function inspect() {
    void run(async () => {
      const result = await call<Omit<Preview, 'raw'>>('preview', { pack: raw })
      reset()
      setPreview({ ...result, raw })
      setEditor(false)
    })
  }

  function register() {
    if (!pack?.enabled || !review || !selected.length || preview) return
    void run(async () => {
      const result = await call<{ items: SourceFields[] }>('select', {
        id: pack.id,
        revision: pack.revision,
        ids: selected,
      })
      if (!active.current) return
      const { added, skipped } = await rpc<{ added: number; skipped?: number }>('search_add', {
        items: result.items,
      })
      reset()
      const excluded = skipped ? '已跳过 ' + skipped + ' 个暂停或退出的入口。' : ''
      setNotice('新登记 ' + added + ' 个入口，尚未验证。' + excluded + '可在来源管理中手动试采。')
      refresh()
      setData(await call<Catalog>('list', { id: pack.id }))
    })
  }

  return (
    <section className="jd-packs" aria-label="企业来源包" aria-busy={busy}>
      <div className="jp-bar">
        <div className="jp-grow">
          <h3>企业来源包</h3>
          <small>本地 JSON 目录 · 安装和登记均不会联网或开启定时采集</small>
        </div>
        <Button small icon={RefreshCw} disabled={busy} onClick={() => void load()}>
          刷新目录
        </Button>
        <Button
          small
          icon={FileJson}
          disabled={busy || !!decision}
          onClick={() => {
            reset()
            setError('')
            setNotice('')
            setEditor(!editor)
          }}
        >
          {editor ? '返回目录' : '导入 / 更新 JSON'}
        </Button>
      </div>
      {error && (
        <p className="jp-error" role="alert">
          {error}
        </p>
      )}
      {notice && (
        <p className="jp-note" role="status">
          {notice}
        </p>
      )}
      {editor ? (
        <div className="jp-editor">
          <div className="jp-bar">
            <input
              type="file"
              aria-label="选择来源包 JSON 文件"
              accept=".json,application/json"
              disabled={busy}
              onChange={(e) => {
                const file = e.currentTarget.files?.[0]
                e.currentTarget.value = ''
                if (!file) return
                void run(async () => {
                  setRaw('')
                  if (file.size > 512 * 1024) throw new Error('来源包不能超过 512 KiB')
                  setRaw(await file.text())
                })
              }}
            />
            <Button small disabled={busy} onClick={() => setRaw(example)}>
              填入示例
            </Button>
          </div>
          <small>
            选择文件或粘贴 JSON。每包最多 500 个公开 HTTPS 入口。更新时沿用包
            ID，递增版本号。示例网址仅占位，请替换后使用。
          </small>
          <textarea
            value={raw}
            rows={9}
            spellCheck={false}
            disabled={busy}
            aria-label="来源包 JSON"
            placeholder="粘贴来源包，或点「填入示例」查看格式"
            onChange={(e) => setRaw(e.target.value)}
          />
          <Button small kind="primary" disabled={busy || !raw.trim()} onClick={inspect}>
            校验并预览
          </Button>
        </div>
      ) : pack && data ? (
        <>
          <div className="jp-bar jp-selector">
            {preview ? (
              <strong className="jp-grow">待确认 · {pack.name}</strong>
            ) : (
              <select
                aria-label="选择来源包"
                className="jp-grow"
                disabled={busy || !!decision}
                value={pack.id}
                onChange={(e) => void load(e.target.value)}
              >
                {data.packs.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.builtin ? '内置 · ' : ''}
                    {p.name} · {p.count} 条 · {!p.installed ? '待安装' : p.enabled ? '可选择' : '已停用'}
                  </option>
                ))}
              </select>
            )}
            {preview ? (
              <>
                <Button
                  small
                  disabled={busy}
                  onClick={() => {
                    reset()
                    setEditor(true)
                  }}
                >
                  返回编辑
                </Button>
                <Button
                  small
                  kind="primary"
                  disabled={busy || (updating && !canUpdate)}
                  onClick={() => change(updating ? 'update' : 'install')}
                >
                  {updating ? '确认更新' : '确认安装'}
                </Button>
              </>
            ) : !pack.installed ? (
              <Button small kind="primary" disabled={busy} onClick={() => change('install')}>
                安装内置包
              </Button>
            ) : (
              <>
                {pack.builtin && newer(pack.bundledVersion, pack.version) && (
                  <Button small disabled={busy || !!decision} onClick={() => change('update')}>
                    更新到 {pack.bundledVersion}
                  </Button>
                )}
                <Button
                  small
                  disabled={busy || !!decision}
                  onClick={() => change(pack.enabled ? 'disable' : 'enable')}
                >
                  {pack.enabled ? '停用' : '启用'}
                </Button>
                {pack.previousVersion && (
                  <Button
                    small
                    icon={RotateCcw}
                    disabled={busy || !!decision}
                    onClick={() => setDecision('rollback')}
                  >
                    回滚至 {pack.previousVersion}
                  </Button>
                )}
                <Button small kind="text" disabled={busy || !!decision} onClick={() => setDecision('remove')}>
                  移除
                </Button>
              </>
            )}
          </div>
          <small className="jp-info">
            {pack.id} · {updating && pack.currentVersion + ' → '}
            {pack.version} · {pack.count} 个未验证候选 · 已在来源或待核列表{' '}
            {items.filter((s) => s.known).length} 个
          </small>
          {updating && !canUpdate && <p className="jp-error">同 ID 的包已安装。请提高版本号再更新。</p>}
          {pack.builtin && (
            <small className="jp-info">
              北森、飞书静态候选。标签取自名称、网址和适配器。企业性质、规模、在招情况均待核实。
            </small>
          )}
          {!preview && !pack.enabled && (
            <small className="jp-info">
              {pack.installed ? '已停用，仅可预览。' : '安装后可按需勾选，默认不选中任何入口。'}
            </small>
          )}
          {decision === 'remove' || decision === 'rollback' ? (
            <div className="jp-bar jp-warning">
              <span className="jp-grow">
                {decision === 'remove' ? '移除本地安装记录及回滚副本？' : '恢复上一版本？当前版本将被替换。'}
                已登记来源和定时计划不受影响。
              </span>
              <Button small disabled={busy} onClick={() => setDecision(undefined)}>
                取消
              </Button>
              <Button small disabled={busy} onClick={() => change(decision)}>
                {decision === 'remove' ? '确认移除' : '确认回滚'}
              </Button>
            </div>
          ) : (
            <>
              {!review && (
                <div className="jp-bar jp-filters">
                  <input
                    type="search"
                    className="jp-grow"
                    aria-label="搜索来源包候选"
                    placeholder="企业、网址、标签"
                    disabled={busy}
                    value={query}
                    onChange={(e) => setQuery(e.target.value)}
                  />
                  <select
                    aria-label="来源类别"
                    disabled={busy}
                    value={category}
                    onChange={(e) => setCategory(e.target.value)}
                  >
                    <option value="">全部类别</option>
                    {groups.map((c) => (
                      <option key={c} value={c}>
                        {c}
                      </option>
                    ))}
                  </select>
                  <select
                    aria-label="来源标签"
                    disabled={busy}
                    value={tag}
                    onChange={(e) => setTag(e.target.value)}
                  >
                    <option value="">全部标签</option>
                    {tags.map((t) => (
                      <option key={t} value={t}>
                        {t}
                      </option>
                    ))}
                  </select>
                </div>
              )}
              <div className="jp-bar jp-actions">
                <strong className="jp-grow">
                  {review ? '核对以下 ' + shown.length + ' 个入口及网址' : '匹配 ' + shown.length + ' 个'}
                  {canChoose && ' · 已选 ' + selected.length + ' / ' + limit}
                </strong>
                {canChoose && (
                  <>
                    <Button
                      small
                      disabled={busy || !more}
                      onClick={() => setSelected([...selected, ...available.slice(0, more).map((s) => s.id)])}
                    >
                      {more && available.length > more ? '选前 ' + more + ' 个' : '勾选匹配项'}
                    </Button>
                    <Button small disabled={busy || !selected.length} onClick={() => setSelected([])}>
                      清空
                    </Button>
                    <Button
                      small
                      kind="primary"
                      disabled={busy || !selected.length}
                      onClick={() => setDecision('review')}
                    >
                      核对所选
                    </Button>
                  </>
                )}
                {review && (
                  <Button small disabled={busy} onClick={() => setDecision(undefined)}>
                    返回调整
                  </Button>
                )}
              </div>
              <div className="jp-list" key={pack.id + String(review) + category + tag + query}>
                {!shown.length && <p>本包没有匹配入口。可调整筛选，或导入标注了该类别和标签的自建包。</p>}
                {shown.map((s) => (
                  <label key={s.id} className="jp-row" data-picked={chosen.has(s.id)}>
                    {canChoose && (
                      <input
                        type="checkbox"
                        aria-label={'选择 ' + s.name}
                        checked={chosen.has(s.id)}
                        disabled={
                          busy || s.known || s.blocked || (!chosen.has(s.id) && selected.length >= limit)
                        }
                        onChange={(e) =>
                          setSelected(
                            e.target.checked ? [...selected, s.id] : selected.filter((id) => id !== s.id),
                          )
                        }
                      />
                    )}
                    <span className="jp-grow">
                      <strong>{s.name}</strong>{' '}
                      <small>
                        {s.category} · {s.adapter} {s.tags}
                      </small>
                      <small className="jp-url">{s.url}</small>
                    </span>
                    {s.blocked ? <small>暂停或退出</small> : s.known && <small>已有记录</small>}
                  </label>
                ))}
              </div>
              {review ? (
                <div className="jp-bar jp-warning">
                  <span className="jp-grow">
                    仅登记到来源管理。请先核对招聘主体和公开网址，后续试采需另行操作。
                  </span>
                  <Button small kind="primary" disabled={busy} onClick={register}>
                    确认登记 {selected.length} 个来源
                  </Button>
                </div>
              ) : (
                <small className="jp-info">
                  来源包只管理可选目录。停用、更新或移除包均不改变已有来源和计划。
                </small>
              )}
            </>
          )}
        </>
      ) : busy ? (
        <p>正在读取本地目录…</p>
      ) : null}
    </section>
  )
}
