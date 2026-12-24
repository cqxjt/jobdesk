import { Button } from '../shared'

export type SourceExtension = {
  id: string
  name: string
  summary: string
  mode: 'builtin' | 'manual' | 'reserved' | 'disabled'
  version?: string
  apiVersion?: number
  timeoutSeconds?: number
  enabled: boolean
  revision?: number
  previousEnabled?: boolean | null
  configError?: string
}

const labels: Record<SourceExtension['mode'], string> = {
  builtin: '内置采集',
  manual: '人工核查',
  reserved: '仅供参考',
  disabled: '声明无效',
}

export function ExtensionInventory({
  entries,
  busy,
  change,
}: {
  entries?: SourceExtension[]
  busy: boolean
  change: (entry: SourceExtension, restore: boolean) => void
}) {
  if (!entries?.length) return null
  const builtins = entries.filter((x) => x.mode === 'builtin')
  return (
    <details className="sc-extensions">
      <summary>
        管理采集扩展 · 已启用 {builtins.filter((x) => x.enabled).length} / {builtins.length} 个内置扩展
      </summary>
      <p>
        停用会暂停该扩展的采集和定时检查，保留岗位、断点与计划。启用后请重新核对定时范围。
        恢复上次配置只撤销一次开关变更，不会降级程序版本。
      </p>
      <ul>
        {entries.map((entry) => (
          <li key={entry.id}>
            <div>
              <strong>{entry.name}</strong>
              <span>
                {entry.mode === 'builtin' ? (entry.enabled ? '已启用' : '已停用') : labels[entry.mode]}
              </span>
            </div>
            <small>{entry.summary}</small>
            {entry.mode === 'builtin' && (
              <>
                <small>
                  扩展 {entry.version} · 接口 v{entry.apiVersion} · 单页 {entry.timeoutSeconds} 秒上限
                </small>
                {entry.configError ? (
                  <small className="warning">{entry.configError}</small>
                ) : (
                  <div className="sc-ext-actions">
                    <Button
                      small
                      disabled={busy || entry.revision === undefined}
                      aria-label={(entry.enabled ? '停用' : '启用') + entry.name}
                      onClick={() => change(entry, false)}
                    >
                      {entry.enabled ? '停用' : '启用'}
                    </Button>
                    {typeof entry.previousEnabled === 'boolean' && (
                      <Button
                        small
                        kind="text"
                        disabled={busy || entry.revision === undefined}
                        aria-label={entry.name + '恢复上次配置为' + (entry.previousEnabled ? '启用' : '停用')}
                        onClick={() => change(entry, true)}
                      >
                        恢复上次配置（{entry.previousEnabled ? '启用' : '停用'}）
                      </Button>
                    )}
                  </div>
                )}
              </>
            )}
          </li>
        ))}
      </ul>
    </details>
  )
}
