# 搜索契约 v1

| 边界 | 生产者与消费者 | 约定 |
| --- | --- | --- |
| [来源扩展声明](./source-manifest.schema.json) | 发布清单 → 核心注册策略 | [Rust 校验](../../src-tauri/src/core/extensions.rs)检查注册标识、API 主版本、运行方式和权限。 |
| [单页读写](./source-page.schema.json) | 扩展宿主 ↔ 原生工作进程 | [Rust 类型](../../src-tauri/src/contracts/source_v1.rs)定义 v1 标准输入输出。 |
| [岗位观察与回执](../../src-tauri/src/contracts/jobs_v1.rs) | 搜索模块 ↔ 岗位模块 | 进程内调用，共用同一 SQLite 事务。 |
| [只读观察](./browser-observation.schema.json) | 工作台 ↔ 本地回执校验进程 | 当前只做离线预览。没有浏览器连接、登录、自动入库或投递。 |

JSON Schema 用于记录协议与后续跨语言开发。实际程序执行 Rust 类型、注册策略、网址校验和岗位字段校验，没有添加 JSON Schema 运行时依赖。

## 单页请求

```json
{"v":1,"name":"示例科技","url":"https://example.org/jobs","page":1,"next":""}
```

单次进程对应一条请求和一条 UTF-8 JSON 回执。入参上限 20,000 字节。宿主限制回执为 8 MiB，单页时间由清单声明且不得超出 95 秒。父进程先匹配扩展，子进程再次执行相同的准入策略。只允许受信构建中已有的驱动。调用方不能提供命令行、代码路径、代理、认证头或目标数据库。

```json
{
  "v": 1,
  "data": {
    "page": {
      "jobs": [{"company":"示例科技","title":"产品运营","source":"https://example.org/jobs/42","jd":"负责用户反馈整理。","notes":"未列资格条件，待核"}],
      "total": 1, "offset": 0, "scope": "公开页面", "missing": 1
    },
    "authoritative": false,
    "next": "",
    "discovered": []
  }
}
```

失败只返回 v 和 error。空清单、受阻、暂时失败、解析异常各自处理。未知字段、异常回执和不支持的版本按失败处理。发现的候选是名称和网址组成的二元组，最多接收前 10 对，需进入待核流程。声明为 manual 或 reserved 的入口没有执行权限。

## 数据一致性

- 页号从 1 开始，offset 从 0 开始。authoritative 表示适配器能提供指定范围的清单总数。单页返回成功不能直接证明全量完成。missing 表示当前页详情不全条数，与疑似下架不同。
- M01 确认清单范围、偏移、总数、续页及本轮进度。试采只写样例回执，不向 M02 提交岗位。接收到最后一页且范围稳定时才能把覆盖类型设为 CompleteListing。其他情况为 Observations。
- M02 拥有岗位标识、原文证据和版本。利用来源和职位编号或独立链接确认身份，拒绝同轮重复页。M02 同步返回新增、变化、重复三项计数。M01 保存断点与回执，整页一并提交，任何环节失败均回滚。
- 该同步回执用于当前事务。变更事件与业务数据一同提交。解锁后通过 `module_status` 传入 `after` 读取，按 `seq` 去重。遇到 `reset` 重新取快照。来源、页面或插件不能提交批准、生成简历或触发发送。
- v1 的请求和回执字段严格匹配。需改变字段集合或语义时，新增协议版本及入口并保留 v1 读取路径。现有工作台状态接口只增加可选 extensions 描述。旧客户端可继续显示来源。

## 只读预览的强制边界

`observation_begin` 需要本人选择范围并同意，120 秒后过期。同一时刻仅保留一个有效请求。`observation_preview` 消耗请求并交由 `--browser-observation-v1` 校验，失败也会消耗。`observation_cancel`、锁定与恢复均使旧请求失效。浏览器端接入时还须核实实际页面域名。只接收与活动请求相符的编号、页码和来源。重复、过期、锁定后的结果丢弃。不会把网页文本视为命令。限定 jobs.search.visible、jobs.observed 和 jobs.stopped 三类消息。分页和筛选后的站内列表固定为局部观察。发现登录、验证或受限立即停止。详情缺失不得补写推断内容。
