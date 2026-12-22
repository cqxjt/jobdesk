import { useState } from 'react'
import { McpPanel } from './mcp'
import { FeedSchedule } from './feed-clock'
import {
  Activity,
  ArrowDownToLine,
  BookOpenCheck,
  Check,
  ChevronRight,
  Database,
  FileLock2,
  FilePlus2,
  LockKeyhole,
  MailCheck,
  Network,
  Pause,
  Play,
  Plus,
  RotateCcw,
  Save,
  ShieldCheck,
  Sparkles,
  Trash2,
  Unplug,
} from 'lucide-react'
import {
  findJob,
  goJob,
  jobName,
  modelName,
  stamp,
  type Owner,
  type Rules,
  type Round,
  type Managed,
  type Provider,
} from './data'
import {
  Badge,
  Button,
  CheckBox,
  Empty,
  Field,
  Heading,
  IconButton,
  More,
  Notice,
  Pills,
  Section,
  useDesk,
} from './shared'

function Modes() {
  const a = useDesk(),
    { desk: d } = a
  const review = d.mode === 'review'
  const [plan, setPlan] = useState<Managed>(d.managed)
  const spec = d.managed
  const dirty = JSON.stringify(plan) !== JSON.stringify(spec)
  const [filter, setFilter] = useState('all')
  const groups = ['模拟通过', '转为人工', '核实回执', '超出上限', '只跟进', '排除']
  const routeJobs = d.jobs
    .filter((j) => filter === 'all' || j.projection.route === filter)
    .sort((x, y) => groups.indexOf(x.projection.route) - groups.indexOf(y.projection.route))
  const item = (k: 'limit' | 'minimum' | 'days', name: string, min: number, max: number) => (
    <Field label={name}>
      <input
        type="number"
        value={plan[k] || ''}
        min={min}
        max={max}
        onChange={(e) => setPlan({ ...plan, [k]: Number(e.currentTarget.value) })}
      />
    </Field>
  )
  return (
    <div className="stack">
      <div className="card stack">
        <Section title="当前运行方式">
          <Badge>{review ? '审核模式' : '手动模式'}</Badge>
        </Section>
        <div className="mode-options">
          {[
            ['manual', '手动', '运行时只筛选和去重，按需手工准备材料。'],
            ['review', '审核', '运行时筛选、去重、按个人资料起草，逐份或批量审核。'],
            ['managed', '全托管', '按下方规则演练。保留人工复核，不开放自动发送。'],
          ].map(([mode, label, desc]) => (
            <button
              key={mode}
              className={'mode-option ' + (mode === d.mode ? 'active' : '')}
              disabled={mode === 'managed' || d.mode === mode}
              onClick={() => a.call('mode', { mode }, '已切换模式，之前的批准需重新核对')}
            >
              <strong>
                {label}
                {mode === d.mode && <Check size={15} />}
                {mode === 'managed' && (
                  <Badge dot={false} color="purple">
                    仅演练
                  </Badge>
                )}
              </strong>
              <p>{desc}</p>
            </button>
          ))}
        </div>
        <div className="steps">
          {[
            '读取来源',
            '筛选与去重',
            review ? '生成初稿' : '手工备稿',
            '本人审核',
            '确认渠道',
            '核实回执',
          ].map((s, i) => (
            <span key={i}>
              <b>{i + 1}</b>
              {s}
              {i < 5 && <ChevronRight size={14} />}
            </span>
          ))}
        </div>
        <small>由你点击“运行筛选”启动。切换模式会撤销尚未使用的批准，不影响历史记录。</small>
      </div>
      <div className="settings-grid">
        <div className="card stack">
          <Section title="全托管演练条件" />
          <Field label="允许的公司" help="用逗号或换行分隔，填写岗位中显示的公司全名。留空时全部转人工。">
            <textarea
              rows={3}
              value={plan.companies}
              placeholder="一行一家公司"
              onChange={(e) => setPlan({ ...plan, companies: e.currentTarget.value })}
            />
          </Field>
          {item('minimum', '固定月薪下限（元）', 0, 1000000)}
          <div className="two-fields">
            {item('days', '核实有效期（天）', 1, 30)}
            {item('limit', '每轮上限（份）', 1, 50)}
          </div>
          <small>
            取演练下限与求职偏好中较高的金额。底薪未知或官网需本人登录时，转为人工处理。仅检查已连接邮箱的投递条件。
          </small>
          <Button
            kind="soft"
            icon={Play}
            onClick={() => a.call('managed_preview', { settings: plan }, '已重新演练，没有发信或提交')}
          >
            保存条件并演练
          </Button>
        </div>
        <div className="card stack">
          <Section title="演练结果">
            <Badge color="purple" dot={false}>
              {d.jobs.filter((j) => j.projection.route === '模拟通过').length} 份通过
            </Badge>
          </Section>
          {dirty && <Notice variant="warn">下方按上次保存的条件展示。请先保存修改。</Notice>}
          <select value={filter} aria-label="演练类型" onChange={(e) => setFilter(e.target.value)}>
            <option value="all">全部岗位 · {d.jobs.length}</option>
            {groups.map((k) => (
              <option key={k} value={k}>
                {k} · {d.jobs.filter((j) => j.projection.route === k).length}
              </option>
            ))}
          </select>
          <div className="projections">
            {routeJobs.map((j) => (
              <button className="projection" key={j.id} onClick={() => goJob(a, j)}>
                <div>
                  <strong>{jobName(j)}</strong>
                  <Badge dot={false} color={j.projection.route === '模拟通过' ? 'blue' : 'grey'}>
                    {j.projection.route}
                  </Badge>
                </div>
                <small>{j.projection.reasons.join(' · ') || '满足模拟条件，仅演练，不会投出。'}</small>
              </button>
            ))}
            {!routeJobs.length && <Empty title="当前分类没有岗位" />}
          </div>
        </div>
      </div>
    </div>
  )
}
export function RoundSummary({ run: r }: { run: Round }) {
  return (
    <div className="round-summary">
      <div className="metrics">
        {[
          ['读取', r.read],
          ['新增', r.new],
          ['重复', r.duplicate],
          ['排除或跳过', r.rejected],
          ['新稿', r.drafts],
          ['待审核', r.ready],
        ].map(([name, v]) => (
          <div key={name}>
            <b>{v}</b>
            <small>{name}</small>
          </div>
        ))}
      </div>
      <p>{r.text}</p>
      {r.local > 0 && <p>已处理 {r.local} 个本地线索文件。</p>}
      {!!r.errors.length && (
        <Notice variant="warn">
          {r.errors.map((e, i) => (
            <p key={i}>{e}</p>
          ))}
        </Notice>
      )}
    </div>
  )
}
function Runs() {
  const a = useDesk(),
    d = a.desk
  return (
    <div className="stack">
      {d.runs.length ? (
        <>
          <div className="card stack">
            <Section title="上次运行">
              <small>{stamp(d.runs[0].at)}</small>
            </Section>
            <RoundSummary run={d.runs[0]} />
            <div className="row">
              <More page={{ tab: 'review' }}>待我审核</More>
              <More page={{ tab: 'jobs', scope: 'filtered' }}>已排除</More>
            </div>
          </div>
          {d.runs.length > 1 && (
            <div className="card">
              <Section title="历史运行" />
              {d.runs.slice(1).map((r) => (
                <details key={r.id} className="stack-item">
                  <summary>
                    {stamp(r.at)} · 新增 {r.new} 个岗位 · {r.drafts} 份新稿
                  </summary>
                  <RoundSummary run={r} />
                </details>
              ))}
            </div>
          )}
        </>
      ) : (
        <Empty title="还没有运行记录" />
      )}
      <div className="card">
        <Section title="操作明细" />
        <div className="audit">
          {d.audit
            .slice()
            .reverse()
            .slice(0, 160)
            .map((e, i) => (
              <div key={i} className="stack-item">
                <div className="row space">
                  <strong>
                    {e.what}
                    {e.job ? ' · ' + (findJob(d, e.job)?.company || '历史岗位') : ''}
                  </strong>
                  <small>{e.at}</small>
                </div>
                <p className="prose">{e.detail}</p>
                {e.hash && <small>材料摘要　{e.hash.slice(0, 16)}</small>}
              </div>
            ))}
        </div>
      </div>
    </div>
  )
}
function Providers() {
  const a = useDesk(),
    d = a.desk
  const [id, select] = useState(d.provider.id)
  const [draft, edit] = useState<Provider | null>(null)
  const [token, secret] = useState('')
  const [clear, reset] = useState(false)
  const [makeDefault, setDefault] = useState(false)
  const [removing, confirmRemove] = useState(false)
  const saved = d.providers.find((entry) => entry.id === id)
  const p: Provider = draft ??
    saved ?? {
      id: '',
      kind: 'compatible',
      name: '',
      model: '',
      base: '',
      web_search: false,
      has_key: false,
      status: '',
      last: '',
    }
  const codex = p.kind === 'codex'
  const isDefault = id === d.provider.id
  const preferred = d.providers.find((p) => p.id === d.search_profile)
  const waiting = !!a.busy || a.task?.state === 'running'
  const locked = waiting || removing
  const moved = !!saved && p.base !== saved.base
  const displayName = (entry: Provider) => (entry.kind === 'codex' ? '本机 Codex' : entry.name || entry.model)
  const dirty =
    !saved ||
    !!token ||
    clear ||
    moved ||
    p.name !== saved.name ||
    p.model !== saved.model ||
    p.web_search !== saved.web_search
  function selectProfile(next: string) {
    secret('')
    reset(false)
    setDefault(false)
    confirmRemove(false)
    edit(null)
    select(next)
  }
  function setAddress(base: string, name = p.name) {
    if (base === p.base) return
    secret('')
    reset(false)
    edit({ ...p, name, base, web_search: false })
  }
  async function save() {
    if (locked || !dirty) return
    const result = await a.call(
      'provider',
      {
        provider: { ...p, name: p.name.trim() },
        key: token,
        clear: clear || (moved && !token),
        make_default: isDefault || makeDefault,
      },
      '已保存模型配置，可单独测试连接。',
    )
    if (result?.id) selectProfile(result.id)
  }
  async function remove() {
    if (!saved || codex || isDefault || waiting || !removing) return
    if (await a.call('remove_provider', { profile: id }, '已移除此模型及对应密钥')) {
      selectProfile(d.provider.id)
    }
  }
  return (
    <div className="settings-grid">
      <div className="card stack">
        <Section title="接入模型" num={d.providers.length}>
          <Button small kind="soft" icon={Plus} disabled={locked || !id} onClick={() => selectProfile('')}>
            {d.providers.length === 1 ? '其他兼容模型' : '新增模型'}
          </Button>
        </Section>
        <select
          aria-label="选择已保存模型"
          title="选择要查看或编辑的配置。切换时会保留原来的默认模型。"
          disabled={locked}
          value={id}
          onChange={(e) => selectProfile(e.currentTarget.value)}
        >
          {!id && <option value="">新增兼容模型</option>}
          {d.providers.map((entry) => (
            <option key={entry.id} value={entry.id}>
              {entry.id === d.provider.id ? '默认 · ' : ''}
              {displayName(entry)}
              {entry.name && entry.model && entry.model !== entry.name ? ' · ' + entry.model : ''}
              {entry.base &&
              d.providers.some((other) => other.id !== entry.id && displayName(other) === displayName(entry))
                ? ' · ' + entry.base + ' · ' + entry.id.slice(0, 6)
                : ''}
            </option>
          ))}
        </select>
        {saved && (
          <div className="row wrap-row">
            {isDefault ? (
              <Badge color="blue">默认模型</Badge>
            ) : (
              <Button
                small
                disabled={locked || dirty}
                onClick={() => a.call('provider_default', { profile: id }, '已设为评估和改稿的默认模型')}
              >
                设为默认
              </Button>
            )}
            {!dirty && saved.web_search && (
              <Badge color="purple" dot={false}>
                {codex ? '联网搜岗' : '已标记支持搜岗'}
              </Badge>
            )}
            {!codex && !isDefault && !removing && (
              <Button
                small
                kind="text"
                icon={Trash2}
                disabled={waiting || dirty}
                onClick={() => confirmRemove(true)}
              >
                移除模型
              </Button>
            )}
          </div>
        )}
        {removing && saved && (
          <Notice variant="warn">
            确认移除“{saved.name || saved.model}”的配置和密钥？已保存的岗位和简历会保留。
            <div className="row wrap-row">
              <Button small disabled={waiting} onClick={() => confirmRemove(false)}>
                取消
              </Button>
              <Button small disabled={waiting} icon={Trash2} onClick={remove}>
                确认移除
              </Button>
            </div>
          </Notice>
        )}
        {codex ? (
          <p>使用 Windows 版 Codex 的已有登录。测试只验证本机连接与账户状态。</p>
        ) : (
          <>
            <Field label="显示名称">
              <input
                placeholder="例如 本机模型"
                disabled={locked}
                maxLength={60}
                value={p.name}
                onChange={(e) => edit({ ...p, name: e.target.value })}
              />
            </Field>
            <Field
              label="接口地址"
              help="使用兼容 Chat Completions 的接口。远端需用 HTTPS，本机可用 HTTP 回环地址。"
            >
              <input
                spellCheck={false}
                autoComplete="off"
                placeholder="https://服务商域名/v1"
                maxLength={512}
                disabled={locked}
                value={p.base}
                onChange={(e) => setAddress(e.target.value.trim())}
              />
            </Field>
            <div className="row wrap-row">
              {[11434, 1234].map((port) => (
                <Button
                  key={port}
                  small
                  kind="text"
                  disabled={locked}
                  onClick={() => setAddress('http://127.0.0.1:' + port + '/v1', p.name || '本机模型')}
                >
                  填入本机 {port} 地址
                </Button>
              ))}
            </div>
          </>
        )}
        <Field label={'模型 ID' + (codex ? '（可选）' : '')}>
          <input
            maxLength={120}
            disabled={locked}
            placeholder={codex ? '留空使用 Codex 默认设置' : '按服务商或本地模型名称准确填写'}
            value={p.model}
            onChange={(e) => edit({ ...p, model: e.target.value.trim(), web_search: codex })}
          />
        </Field>
        {!codex && (
          <>
            <Field
              label="API 密钥"
              help={
                moved && saved?.has_key
                  ? '接口地址已改。保存后旧密钥会移除，请按需填写新密钥。'
                  : '每个配置单独保存密钥，备份不包含密钥。'
              }
            >
              <input
                key={id}
                value={token}
                type="password"
                maxLength={4096}
                disabled={clear || locked}
                autoComplete="new-password"
                onChange={(e) => secret(e.target.value)}
                placeholder={saved?.has_key && !moved ? '已保存 · 留空不变' : '无密钥的本机服务可留空'}
              />
            </Field>
            {saved?.has_key && !moved && (
              <CheckBox
                checked={clear}
                disabled={locked}
                onChange={(e) => {
                  reset(e.target.checked)
                  secret('')
                }}
              >
                移除已存密钥
              </CheckBox>
            )}
            <div>
              <CheckBox
                checked={p.web_search}
                disabled={locked}
                onChange={(e) => edit({ ...p, web_search: e.target.checked })}
              >
                此接口已支持联网搜岗
              </CheckBox>
              <small>仅当该接口能直接检索网页时勾选。更换地址或模型 ID 后需重新确认。</small>
            </div>
            {!saved && (
              <CheckBox
                checked={makeDefault}
                disabled={locked}
                onChange={(e) => setDefault(e.target.checked)}
              >
                设为评估和改稿的默认模型
              </CheckBox>
            )}
            <small>测试会向当前接口发送一条不含求职材料的短请求，服务商可能收费。</small>
          </>
        )}
        <div className="row wrap-row">
          <Button
            kind="primary"
            icon={Save}
            onClick={save}
            disabled={!dirty || locked || (!codex && (!p.base || !p.model))}
          >
            保存接入
          </Button>
          <Button
            icon={Activity}
            disabled={dirty || locked}
            onClick={() => a.call('test_model', { profile: id })}
          >
            测试已保存的连接
          </Button>
          {dirty && (
            <Button small kind="text" disabled={locked} onClick={() => selectProfile(id || d.provider.id)}>
              {id ? '还原修改' : '取消新增'}
            </Button>
          )}
        </div>
        {dirty && <small>请先保存再测试。切换模型会丢弃未保存的修改。</small>}
        {!dirty && saved?.last && (
          <Notice>
            {stamp(saved.last)}　{saved.status}
          </Notice>
        )}
      </div>
      <div className="stack tight">
        <div className="card stack">
          <Section title="按任务选择模型" />
          <h3>自动搜岗</h3>
          <p>
            在“运行筛选 → 自动搜岗”选择模型。当前首选为
            <strong>{preferred?.name || preferred?.model || 'Codex'}</strong>
            。联网检索由接口提供，结果需逐条核对官网。
          </p>
          <h3>评估岗位与改稿</h3>
          <p>
            默认使用 <strong>{modelName(d)}</strong>
            。查看要发送的文字，确认后再请求。模型给出的改稿建议可另存为新版本。
          </p>
          <Notice>测试连接只检查服务是否响应。模型不能批准投递、发送简历、读取邮箱或改投递状态。</Notice>
        </div>
        <div className="card stack">
          <Section title="没有 API 也可以交接岗位" />
          <p>复制搜岗要求到其他聊天软件，粘贴返回的岗位列表。也可以让工具直接写入本机线索文件夹。</p>
          <More click={() => a.open({ kind: 'leads' })}>粘贴岗位</More>
          <More page={{ tab: 'manager', section: 'feeds' }}>查看岗位来源</More>
        </div>
      </div>
    </div>
  )
}
function Sources() {
  const a = useDesk(),
    d = a.desk
  const [name, rename] = useState('')
  const [url, link] = useState('')
  async function save() {
    if (
      await a.call(
        'feed',
        { feed: { name: name.trim(), url, active: true } },
        '已添加来源，下次联网筛选时读取',
      )
    ) {
      rename('')
      link('')
    }
  }
  return (
    <div className="settings-grid">
      <div className="stack tight">
        <div className="card stack">
          <Section title="公开岗位来源">
            <Badge dot={false} color="grey">
              {d.feeds.filter((f) => f.active).length} / 10 已启用
            </Badge>
          </Section>
          <Field label="公司或来源名称">
            <input
              value={name}
              maxLength={80}
              placeholder="企业招聘站名称"
              onChange={(e) => rename(e.currentTarget.value)}
            />
          </Field>
          <Field label="公开职位页或 JSON 地址" help="仅限公开 HTTPS 链接，切勿填写登录链接或带令牌的页面。">
            <input
              value={url}
              type="url"
              placeholder="https://"
              spellCheck={false}
              onChange={(e) => link(e.target.value.trim())}
            />
          </Field>
          <Button
            icon={Plus}
            kind="primary"
            onClick={save}
            disabled={!name.trim() || !url || d.feeds.filter((f) => f.active).length >= 10}
          >
            添加来源
          </Button>
          <small>
            支持带 JobPosting 数据的公开网页和部分 JSON
            职位列表。动态加载、跳转或登录页无法读取时，可手动录入职位。
          </small>
        </div>
        <div className="card stack">
          <Section title="其他模型的岗位文件" />
          <p>
            无需连接接口。将公开岗位数据放入本机线索文件夹，下次点击“运行筛选”即可去重、核对条件并准备初稿。
          </p>
          <Button onClick={() => a.call('leads_folder')} icon={FilePlus2}>
            打开岗位线索文件夹
          </Button>
          <details>
            <summary>文件格式与使用说明</summary>
            <div className="stack">
              <small>
                每个文件为 UTF-8 编码的 JSON 数组，最多 40 条、1
                MB。仅放公开的岗位信息，源文件会原样保留。不要写入私人资料或密钥。
              </small>
              <code className="json-example">
                {JSON.stringify(
                  [
                    {
                      company: '公司名称',
                      title: '岗位名称',
                      city: '重庆',
                      source: 'https://example.org/job/1',
                      jd: '岗位职责与要求',
                      pay: '薪资说明',
                    },
                  ],
                  null,
                  2,
                )}
              </code>
              <small>可选字段还有 notes、batch、source_date。文件无法设为已核实或已批准。</small>
            </div>
          </details>
        </div>
        <div className="card stack">
          <Section title="按偏好找岗位" />
          <p>选择支持检索的模型搜岗，或直接粘贴其他工具找到的岗位。请核对官网和实际要求。</p>
          <Button kind="soft" icon={Sparkles} onClick={() => a.open({ kind: 'prompt', purpose: 'search' })}>
            自动搜岗
          </Button>
          <More click={() => a.open({ kind: 'leads' })}>粘贴岗位</More>
          <Button icon={FilePlus2} onClick={() => a.open({ kind: 'edit' })}>
            手工录入岗位
          </Button>
        </div>
      </div>
      <div className="stack tight">
        <FeedSchedule />
        <div className="card">
          <Section title="已配置来源" num={d.feeds.length} />
          {!d.feeds.length ? (
            <Empty icon={Network} title="尚未配置公开职位源" desc="不添加来源也能在本机筛选现有岗位。" />
          ) : (
            d.feeds.map((f) => (
              <div className="stack-item" key={f.id}>
                <div className="row space">
                  <strong>{f.name}</strong>
                  <Badge color={f.active ? 'blue' : 'grey'}>{f.active ? '已启用' : '已暂停'}</Badge>
                </div>
                <p className="url">{f.url}</p>
                <small>
                  {f.last ? stamp(f.last) : '尚未读取'} · {f.state}
                </small>
                {!!f.success && <small>上次成功　{stamp(f.success)}</small>}
                <div className="row">
                  <Button
                    small
                    icon={f.active ? Pause : Play}
                    kind="text"
                    disabled={!f.active && d.feeds.filter((x) => x.active).length >= 10}
                    onClick={() => a.call('toggle_feed', { id: f.id })}
                  >
                    {f.active ? '暂停' : '启用'}
                  </Button>
                  <IconButton
                    icon={Trash2}
                    title="移除来源"
                    onClick={() => a.open({ kind: 'removeFeed', id: f.id })}
                  />
                </div>
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  )
}
function Mailbox() {
  const a = useDesk(),
    d = a.desk
  const [address, edit] = useState(d.mailbox)
  const [token, setToken] = useState('')
  const [disconnect, ask] = useState(false)
  const dirty = address !== d.mailbox || !!token
  async function save(clear: boolean) {
    const r = await a.call(
      'mail_settings',
      { mailbox: clear ? '' : address, key: clear ? '' : token },
      clear ? '已断开邮箱' : '已保存邮箱设置，尚未读取邮件',
    )
    if (r) {
      setToken('')
      ask(false)
      if (clear) edit('')
    }
  }
  return (
    <div className="settings-grid">
      <div className="card stack">
        <Section title="QQ 邮箱">
          <Badge color={d.has_mail ? 'blue' : 'grey'}>{d.has_mail ? '已保存授权码' : '未连接'}</Badge>
        </Section>
        <Field label="本人邮箱地址" help="支持 QQ 邮箱和 Foxmail 地址">
          <input
            autoComplete="off"
            type="email"
            value={address}
            placeholder="name@qq.com"
            onChange={(e) => {
              edit(e.target.value.trim().toLowerCase())
              ask(false)
            }}
          />
        </Field>
        <Field
          label="IMAP / SMTP 授权码"
          help="请在邮箱设置中自行开通，在此填写独立授权码。不要填写登录密码。"
        >
          <input
            type="password"
            autoComplete="new-password"
            value={token}
            placeholder={d.has_mail && address === d.mailbox ? '已保存 · 留空不变' : '仅在本机加密保存'}
            onChange={(e) => setToken(e.target.value)}
          />
        </Field>
        <div className="row wrap-row">
          <Button
            kind="primary"
            icon={Save}
            disabled={!dirty || !address || (!token && address !== d.mailbox)}
            onClick={() => save(false)}
          >
            保存配置
          </Button>
          <Button
            icon={MailCheck}
            disabled={dirty || !d.has_mail}
            onClick={async () => {
              const r = await a.call('sync_mail')
              if (r) a.toast('新增 ' + r.count + ' 条相关记录')
            }}
          >
            只读检查收件箱
          </Button>
        </div>
        {d.mail_status && (
          <Notice>
            {d.mail_status}
            {!!d.mail_ok && <small>最近一次成功　{stamp(d.mail_ok)}</small>}
          </Notice>
        )}
        {d.mailbox &&
          (disconnect ? (
            <Notice variant="warn">
              断开会移除本机授权码，已导入的消息仍然保留。
              <div className="row">
                <Button small onClick={() => ask(false)}>
                  取消
                </Button>
                <Button small onClick={() => save(true)}>
                  确认断开
                </Button>
              </div>
            </Notice>
          ) : (
            <Button kind="text" icon={Unplug} onClick={() => ask(true)}>
              断开当前邮箱
            </Button>
          ))}
      </div>
      <div className="card stack">
        <Section title="消息和投递分开处理" />
        <h3>检查收件箱</h3>
        <p>
          只读检查最近 100
          封的邮件头，保留招聘相关标题、时间与发件人，不自动标记已读。尚未接入短信或招聘软件私信。
        </p>
        <h3>离线导入</h3>
        <p>可从消息中心导入 EML 文件，阅读提取出的正文。来信仅作为线索，核实后再更新进度。</p>
        <h3>邮件投递</h3>
        <p>
          需完整审核收件人、主题、正文和唯一附件。点击最终发送后仍有系统确认框。邮箱送达与对方阅读分开记录。
        </p>
        <More page={{ tab: 'inbox' }}>到消息中心</More>
      </div>
    </div>
  )
}
export function Operations() {
  const a = useDesk(),
    p = a.page
  const tab = p.section || 'mode'
  return (
    <>
      <Heading title="托管中心" sub="管理岗位来源、工作模式和模型连接。演练不会发起投递。">
        <Button icon={Play} kind="primary" onClick={() => a.open({ kind: 'run' })}>
          运行筛选
        </Button>
      </Heading>
      <div className="settings-tabs">
        <Pills
          value={tab}
          change={(k) => a.go({ ...p, section: k }, true)}
          items={[
            ['mode', '运行模式'],
            ['models', '模型接入'],
            ['mcp', 'MCP 接入'],
            ['feeds', '岗位来源'],
            ['mail', '邮箱连接'],
            ['runs', '运行记录'],
          ]}
        />
      </div>
      {tab === 'mode' ? (
        <Modes />
      ) : tab === 'models' ? (
        <Providers />
      ) : tab === 'mcp' ? (
        <McpPanel />
      ) : tab === 'feeds' ? (
        <Sources />
      ) : tab === 'mail' ? (
        <Mailbox />
      ) : (
        <Runs />
      )}
    </>
  )
}
function RulesForm() {
  const a = useDesk(),
    d = a.desk
  const [r, set] = useState<Rules>(d.rules)
  function toggle(k: 'overseas' | 'no_code' | 'no_experience' | 'english_support', label: string) {
    return (
      <CheckBox checked={r[k]} onChange={(e) => set({ ...r, [k]: e.target.checked })}>
        {label}
      </CheckBox>
    )
  }
  const dirty = JSON.stringify(r) !== JSON.stringify(d.rules)
  return (
    <div className="stack">
      <div className="settings-grid">
        <div className="card stack">
          <Section title="基本条件" />
          <div className="two-fields">
            <Field label="学校">
              <input value={r.college} onChange={(e) => set({ ...r, college: e.target.value })} />
            </Field>
            <Field label="本科专业">
              <input value={r.major} onChange={(e) => set({ ...r, major: e.target.value })} />
            </Field>
          </div>
          <div className="two-fields">
            <Field label="毕业年份">
              <input
                type="number"
                min={1990}
                max={2100}
                value={r.year || ''}
                onChange={(e) => set({ ...r, year: Number(e.target.value) })}
              />
            </Field>
            <Field label="期望固定月薪（元）">
              <input
                type="number"
                value={r.floor || ''}
                onChange={(e) => set({ ...r, floor: Number(e.target.value) })}
              />
            </Field>
          </div>
          <Field label="优先城市">
            <input value={r.cities} onChange={(e) => set({ ...r, cities: e.target.value })} />
          </Field>
          <Field label="优先方向">
            <input value={r.directions} onChange={(e) => set({ ...r, directions: e.target.value })} />
          </Field>
          <small>
            使用顿号分隔。薪资未公开或底薪低于偏好时会提示核实。提成、出差补贴和奖金不计入固定部分。
          </small>
        </div>
        <div className="card stack">
          <Section title="筛选规则" />
          {toggle('no_code', '排除编程及计算机相关专业硬性要求')}
          {toggle('no_experience', '排除有最低工作经验或实习门槛的岗位')}
          {toggle('english_support', '排除硬性要求英语流利或六级的岗位')}
          {toggle('overseas', '可以接受长期驻外')}
          <Field label="排除的公司或行业关键词" help="保险类公司始终排除。关键词用顿号或换行分隔。">
            <textarea rows={3} value={r.blocked} onChange={(e) => set({ ...r, blocked: e.target.value })} />
          </Field>
          <small>筛选按岗位文字判断。优先条件和隐性院校偏好仍须结合招聘公告、往届反馈核实。</small>
        </div>
      </div>
      <div className="card stack">
        <Field label="其他求职要求" help="留作个人核对。不会把整段备注发给模型。">
          <textarea rows={4} value={r.note} onChange={(e) => set({ ...r, note: e.target.value })} />
        </Field>
        <div className="row wrap-row">
          <Button
            kind="primary"
            icon={Save}
            disabled={!dirty}
            onClick={() => a.call('rules', { rules: r }, '偏好已保存，岗位已重新筛选')}
          >
            保存并重新筛选
          </Button>
          <small>更改后保留原规则，未提交的材料需要重新审核。</small>
        </div>
      </div>
      <details className="card">
        <summary>历史偏好版本 · {d.rule_history.length}</summary>
        {d.rule_history.length ? (
          d.rule_history
            .slice()
            .reverse()
            .map(([at, v], i) => (
              <div key={i} className="stack-item">
                <strong>{stamp(at)} 前的版本</strong>
                <p>
                  {v.cities} · {v.directions} · 期望月薪 {v.floor} 元
                </p>
                <p>{v.note}</p>
                <Button
                  small
                  onClick={() => {
                    set(v)
                    a.toast('已填入旧版，保存后生效')
                  }}
                >
                  载入此版
                </Button>
              </div>
            ))
        ) : (
          <p>第一次修改后会保留旧版。</p>
        )}
      </details>
    </div>
  )
}
function Profile() {
  const a = useDesk()
  const [s, set] = useState(a.desk.owner)
  const fields: [keyof Owner, string, number, string?][] = [
    ['header', '姓名与联系方式', 2, '首行单独写姓名，下一行写电话与邮箱。'],
    ['education', '教育背景', 3],
    ['projects', '项目经历', 9, '一个项目写成一段，用换行分隔不同项目。'],
    ['activity', '校园经历与实践', 3],
    ['skills', '技能与证书', 4, '每行写一项技能，按岗位方向调整顺序。'],
    ['motivation', '其他希望写进简历的信息', 2],
    ['facts', '核对用事实与限制', 5, '留在本机，不用于直接生成简历或默认模型请求。'],
  ]
  return (
    <div className="card stack">
      <Notice>这些内容用于在本机起草 Word。保存个人资料不会覆盖任何已有文件，也不会改变已批准的版本。</Notice>
      {fields.map(([k, label, n, help]) => (
        <Field key={k} label={label} help={help}>
          <textarea value={s[k]} rows={n} onChange={(e) => set({ ...s, [k]: e.target.value })} />
        </Field>
      ))}
      <div>
        <Button
          kind="primary"
          icon={Save}
          disabled={JSON.stringify(s) === JSON.stringify(a.desk.owner)}
          onClick={() => a.call('owner', { owner: s }, '已更新本机个人资料')}
        >
          保存个人资料
        </Button>
      </div>
    </div>
  )
}
export function Preferences() {
  const a = useDesk(),
    p = a.page
  const tab = p.section || 'rules'
  return (
    <>
      <Heading title="求职偏好" sub="筛选时用当前偏好，生成简历时用你核对过的项目与经历。" />
      <div className="settings-tabs">
        <Pills
          items={[
            ['rules', '筛选偏好'],
            ['profile', '个人资料'],
          ]}
          value={tab}
          change={(k) => a.go({ ...p, section: k }, true)}
        />
      </div>
      {tab === 'rules' ? <RulesForm /> : <Profile />}
    </>
  )
}
export function Security() {
  const a = useDesk(),
    d = a.desk
  const [checked, set] = useState('')
  async function verify() {
    const v = await a.call('verify')
    if (v) set('已校验 ' + v.count + ' 份附件，内容摘要一致。')
  }
  return (
    <>
      <Heading title="数据安全" sub="资料保存在这台电脑，未开启公网访问或手机同步。" />
      <div className="settings-grid">
        <div className="stack tight">
          <div className="card stack">
            <Section title="本机资料">
              <Database size={17} />
            </Section>
            <p>岗位、历史记录、密钥和简历副本在本机加密保存。数据密钥由当前 Windows 用户保护。</p>
            <div className="key-values">
              <span>资料目录</span>
              <b className="wrap">{d.folder}</b>
              <span>数据库</span>
              <b>SQLite {d.db_version}</b>
              <span>本机记录</span>
              <b>
                {d.jobs.length} 个岗位 · {d.files.length} 份附件
              </b>
            </div>
            <Button icon={FileLock2} onClick={verify}>
              校验全部附件
            </Button>
            {checked && <Notice>{checked}</Notice>}
          </div>
          <div className="card stack">
            <Section title="工作台口令">
              <Badge color={d.has_pin ? 'blue' : 'grey'}>{d.has_pin ? '已启用' : '未设置'}</Badge>
            </Section>
            <p>设置后，启动时需要输入口令。离开电脑前，可从左下角锁定工作台或直接按 Win + L。</p>
            <div className="row">
              <Button icon={LockKeyhole} onClick={() => a.open({ kind: 'pin' })}>
                {d.has_pin ? '修改口令' : '设置口令'}
              </Button>
              {d.has_pin && <Button onClick={() => a.call('lock')}>立即锁定</Button>}
            </div>
            <small>工作台口令用于界面锁定。更换 Windows 用户或重装系统前，请先导出独立口令加密的备份。</small>
          </div>
        </div>
        <div className="stack tight">
          <div className="card stack">
            <Section title="备份与恢复">
              <ShieldCheck size={17} />
            </Section>
            <p>备份包括资料、规则、简历和投递记录，不含邮箱授权码、模型密钥与界面口令。</p>
            <Button icon={ArrowDownToLine} kind="primary" onClick={() => a.open({ kind: 'backup' })}>
              导出加密备份
            </Button>
            <Button icon={BookOpenCheck} onClick={() => a.open({ kind: 'test_backup' })}>
              验证备份文件
            </Button>
            <Button icon={RotateCcw} onClick={() => a.open({ kind: 'restore' })}>
              从备份恢复
            </Button>
            <small>先验证再恢复。恢复会将当前资料另存为回退副本，并撤销未使用的投递批准。</small>
          </div>
          <div className="card stack">
            <Section title="哪些内容会离开电脑" />
            <p>打开企业链接会使用系统浏览器。读取公开来源、检查邮箱、调用模型、最终发信都需手动发起。</p>
            <p>原始简历目录和另存的简历副本仍是普通文件，工作台不会改动它们。</p>
            <More page={{ tab: 'manager', section: 'runs' }}>查看操作记录</More>
          </div>
        </div>
      </div>
    </>
  )
}
