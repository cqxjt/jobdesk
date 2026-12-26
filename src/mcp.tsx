import { useRef } from 'react'
import { Cable, Copy, Eye, NotebookPen, ShieldCheck, Unplug } from 'lucide-react'
import { Button, Notice, Section, Badge, useDesk } from './shared'
import './mcp.css'

export function McpPanel() {
  const a = useDesk()
  const { available, config, clients } = a.desk.mcp
  const grant = (id: string, access: string) =>
    a.call(
      'mcp_grant',
      { id, access },
      access === 'clear' || access === 'revoke' ? '已撤销连接权限' : '本次会话权限已更新',
    )
  const box = useRef<HTMLTextAreaElement>(null)
  async function copy() {
    try {
      await navigator.clipboard.writeText(config)
      a.toast('已复制本机 MCP 配置')
    } catch {
      box.current?.focus()
      box.current?.select()
      if (!document.execCommand('copy')) a.toast('已选中配置，按 Ctrl + C 复制')
      else a.toast('已复制本机 MCP 配置')
    }
  }
  return (
    <div className="mcp-panel stack">
      <section className="card stack">
        <Section title="本机模型连接" num={clients.length}>
          {clients.length > 0 ? (
            <Button small icon={Unplug} onClick={() => grant('', 'clear')}>
              全部断开
            </Button>
          ) : (
            <Badge>{available ? '等待连接' : '本机通道未启动'}</Badge>
          )}
        </Section>
        {!available && (
          <Notice variant="warn">
            本机通道未能启动。请退出工作台后重新打开。已有资料仍可使用。
          </Notice>
        )}
        {clients.length === 0 ? (
          <div className="mcp-wait">
            <Cable size={21} />
            <div>
              <strong>新连接会在这里等你授权</strong>
              <p>把下方配置添加到本机模型客户端。连接后，请它查询求职进度并显示连接码。</p>
            </div>
          </div>
        ) : (
          clients.map((c) => (
            <article key={c.id} className="mcp-client">
              <div className="row space wrap-row">
                <strong>
                  {c.name || '未命名客户端'}　<code>{c.id.slice(0, 8)}</code>
                </strong>
                <Badge>
                  {c.access === 'pending'
                    ? '待你授权'
                    : c.access === 'lab'
                      ? '隔离训练'
                      : c.access === 'read'
                        ? '仅查询'
                        : c.access === 'preferences'
                          ? '查询含偏好'
                          : '允许协作'}
                </Badge>
              </div>
              <small>
                {c.at} 请求 · 已操作 {c.calls} 次{c.last ? ' · ' + c.last : ''}
              </small>
              <div className="row wrap-row">
                <Button small disabled={c.access === 'lab'} onClick={() => grant(c.id, 'lab')}>
                  仅训练
                </Button>
                <Button
                  small
                  icon={Eye}
                  disabled={c.access === 'read'}
                  onClick={() => grant(c.id, 'read')}
                >
                  仅查询
                </Button>
                <Button
                  small
                  disabled={c.access === 'preferences'}
                  onClick={() => grant(c.id, 'preferences')}
                >
                  查询含偏好
                </Button>
                <Button
                  small
                  kind="soft"
                  icon={NotebookPen}
                  disabled={c.access === 'write'}
                  onClick={() => grant(c.id, 'write')}
                >
                  允许协作
                </Button>
                <Button small kind="text" onClick={() => grant(c.id, 'revoke')}>
                  {c.access === 'pending' ? '拒绝' : '撤销授权'}
                </Button>
              </div>
            </article>
          ))
        )}
        <small>
          新客户端请先选「仅训练」，通过训练区核验后再授权。熟悉的客户端可由本人直接授权。名称由客户端自行声明。只授权你刚刚发起且连接码一致的请求。待处理请求保留
          5 分钟，授权在空闲 1 小时、锁定、退出或恢复资料后失效。
        </small>
      </section>
      <div className="mcp-grid">
        <section className="card stack">
          <Section title="接入配置">
            <Button icon={Copy} small onClick={copy}>
              复制配置
            </Button>
          </Section>
          <p>
            适用于支持本地 stdio 的客户端。已有其他工具时，在 mcpServers 里加入 jobdesk 这一项。
          </p>
          <textarea
            ref={box}
            aria-label="本机 MCP 配置"
            readOnly
            spellCheck={false}
            rows={10}
            value={config}
          />
          <small>保持工作台打开并解锁。无需填写模型密钥，也无需开放网络端口。</small>
        </section>
        <section className="card stack mcp-policy">
          <Section title="授权后可以做什么" />
          <div>
            <Eye size={17} />
            <div>
              <strong>仅查询</strong>
              <p>
                读取岗位与脱敏
                JD、投递阶段和提醒时间。客户端可能将这些内容交给它使用的云端模型。
              </p>
            </div>
          </div>
          <div>
            <Eye size={17} />
            <div>
              <strong>查询含偏好</strong>
              <p>还可读取城市、方向、专业、毕业年份、薪资偏好、筛选条件和反馈摘要。仍不能写入。</p>
            </div>
          </div>
          <div>
            <NotebookPen size={17} />
            <div>
              <strong>允许协作</strong>
              <p>包含偏好读取权限，还可添加待核岗位、调查来源、简历建议和跟进提醒。建议由你核对后另存为新稿。</p>
            </div>
          </div>
          <div>
            <ShieldCheck size={17} />
            <div>
              <strong>始终由你决定</strong>
              <p>模型无权批准、提交、发信或确认回执，也读不到原始附件、邮件正文和账户密钥。</p>
            </div>
          </div>
        </section>
      </div>
    </div>
  )
}
