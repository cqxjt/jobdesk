# 求职工作台

Windows 单用户桌面应用，默认运行在审核模式。提供岗位搜集、规则筛选、企业调查、简历定制与投递跟踪。[使用说明](docs/使用说明.html) · [MCP 接入](docs/MCP接入.md) · [隔离评测](tools/hy4bench/README.md)

## 0.3.2 岗位对照

模型训练页可以查看本地预筛和模型逐岗回执数量。专用 MCP 评测接口支持公开快照、分批领取、断点续跑和离线报告。真实岗位快照、个人筛选配置、审批记录、简历和运行回执仅留在本机。仓库提供虚构数据测试，运行 `python -B -m unittest discover -s tools/hy4bench -p "test_*.py"` 即可验证回放工具，无需模型账号。

## 日常使用

从桌面或开始菜单打开“求职工作台”。无需开发环境、网页地址或常驻的 Codex 进程。托盘图标和桌面快捷方式都可以恢复隐藏窗口，关闭主窗口会退出应用。

## 0.2.0 工作流

“托管中心 → MCP 接入”提供可复制的本地配置。现有桌面可执行文件以 `--mcp` 启动时只处理标准输入输出。握手和 14 项工具定义见 [接入说明](docs/MCP接入.md)。客户端按进程配对，桌面授权只在内存中有效。标准输入输出遵循 [MCP stdio](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports)。进程之间使用拒绝远程客户端的本机 Windows 命名管道，每次启动随机生成管道名，发现文件由当前用户 DPAPI 保护。外部请求只能经过 `mcp.rs` 中的工具清单，不接触桌面命令路由。

“岗位来源”支持本次解锁期间定时检查公开来源。“岗位简介 → 企业调查”对照公开资料与不同站点的说法。“对应简历 → 按岗位定制简历”支持证据检查、选材、段落比较和生成新版本。“进度追踪”支持提醒、改期、人工核信和已授权 QQ 邮箱的会话内只读检查。完整入口及限制见使用说明。

## 选择搜岗模型

从“运行筛选 → 自动搜岗”或“岗位库 → 自动搜岗”选择本轮模型，可以单独设为搜岗首选。岗位评估与改稿共用另一个默认选择，每次预览前也可切换。切换后需重新检查目标和发送内容，失败不会自动改发其他服务。仍然由用户发起每一轮。

“托管中心 → 模型接入”可保存含内置 Codex 在内的 12 个配置。兼容服务接收 Chat Completions 非流式请求，仅在接口自身能够联网检索时勾选联网搜岗。没有开放任意工具调用或远程写入权限。工作台保留模型来源，岗位默认待核实。

“运行筛选 → 粘贴岗位”支持无接口聊天工具的 JSON 数组。发送要求前可查看文字，粘贴后先检查再确认导入。能写文件的工具也能使用原来的线索目录。两种入口共用字段限制。

## 后台任务

“在本机运行”独立读取已入库的岗位与本机线索。选择联网岗位源或确认一次模型请求后，主窗口可继续使用。转到后台会保留任务，顶部显示耗时和停止按钮。模型若连续 60 秒无进展自动停止。搜岗总时限 180 秒，评估与改稿 90 秒，测试连接 15 秒。不会自动重试。可以在 [项目检查](docs/项目检查.md) 查看尚未覆盖的情况。

Rust 端单独管理任务编号、停止标记、时限和结果。后台请求只持有获准的输入。任务完成后，校验编号和资料版本再写入。停止、锁定和恢复使用同一把锁阻止晚到结果覆盖当前状态。只读状态查询不发起新请求。投递与发件完全独立于这套机制。

## 设计边界

| 环节 | 运行方式 | 停止或转人工的条件 |
| --- | --- | --- |
| 信息进入 | 手工建岗、粘贴岗位、外部岗位文件、公开招聘源、用户确认后的模型搜岗 | URL 无效、重复、内容不完整、站点需登录 |
| 条件筛选 | 读取当前偏好，区分硬性要求、加分项和未知条件 | 明确冲突后不生成投递稿。未披露的学历、经验、薪资由用户判断 |
| 材料准备 | 根据 JD 和方向排序已有项目，保存独立的 Word 初稿。模型改稿以用户选择的内容为限 | 已投与待核材料只读。建议只有经用户核对保存才成为新版本 |
| 审核 | 对公司、岗位、真实渠道、正文、附件摘要、规则等计算版本摘要。批量审核使用单个事务 | 过期、附件缺失、未核资格、来源未核、版本发生变化、重复或待核回执 |
| 提交 | 在原生对话框中再确认。网页交给系统浏览器，邮件使用所选地址和唯一附件 | 先写待核记录，防止结果未知时自动重放。网申在浏览器内由本人完成 |
| 回执与进度 | 正式计数只看已确认的岗位。按消息保留多条证据 | 邮件标题、打开官网、点击审核、传输结果均不自动转成投递成功 |
| 全托管演练 | 不修改投递状态。独立计算公司名单、时间、固定月薪和数量配额 | 正式模式只能选择手动或审核。模拟通过不会生成批准或对外发送 |

所有数据访问都在 Rust 进程完成。桌面端只接受来自主窗口本地页面的受限命令。SQLite 的主索引、每份附件和凭据分别加密，密钥采用当前 Windows 用户的 [DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata) 保护。工作台口令用于界面锁定。导出的独立备份使用 Argon2id 和 AES-256-GCM，密钥及账户授权码不随备份转移。恢复后回到审核模式并暂停外部来源。

- 正式数据库在 `%LOCALAPPDATA%\local.jobdesk.workbench\desk.sqlite3`。开发模式使用该目录下的 `development`，测试使用临时目录。勿用调试脚本修改实际资料库。
- 仅存放公开信息的手工交接文件位于 `%LOCALAPPDATA%\local.jobdesk.workbench\leads`。文件格式和边界见 [岗位入库技能](skills/jobdesk-handoff/SKILL.md)。不需要外部工具访问数据库。
- 默认模型接入使用本机 [Codex App Server](https://developers.openai.com/codex/app-server/)。测试只执行握手与已有账户的状态读取。真实任务须先预览请求并确认。兼容接口采用 [Chat Completions](https://developers.openai.com/api/reference/resources/chat/subresources/completions/methods/create) 文本响应协议，可使用 HTTPS 或回环 HTTP。
- 网页只读取手工配置的公开招聘源，不附带浏览器 Cookie。未开启跨设备服务、自动发送或开机启动。来源和邮箱定时检查各自默认关闭，锁定、恢复、退出后失效。应用不承诺持续实时同步。

## 源码

- `src/` 包括界面、PDF/Word 预览、审核、模型对照和设置。
- `src-tauri/src/domain.rs` 与 `policy.rs` 管理数据、筛选、审核和回执状态。`vault.rs` 管理本机存储、备份和恢复。
- `feeds.rs`、`handoff.rs`、`model.rs`、`mailbox.rs` 分别处理公开来源、本地岗位文件、模型和邮箱。`service.rs` 实现窗口命令。`main.rs` 管理安装版窗口和托盘。
- `src-tauri/examples/` 是首次迁移、核对和独立测试的开发辅助程序，安装包不含这些可执行文件。首次导入程序只接受新库，并从标准输入接收清单。实际求职资料和私人导入清单未放入仓库。

## 开发与验证

需要 Windows x64、WebView2、MSVC C++ 工具、Windows SDK、Rust、Node 与 pnpm。安装版日常使用无需上述编译工具。源码目录内可执行以下命令。若设置外部 CARGO_TARGET_DIR，示例和安装包也位于该目录下。

```powershell
pnpm.cmd install --frozen-lockfile --ignore-scripts
npm.cmd run build
cargo fmt --check --manifest-path src-tauri/Cargo.toml
cargo clippy --all-targets --release --locked --features custom-protocol --manifest-path src-tauri/Cargo.toml -- -D warnings
cargo test --all-targets --release --locked --features custom-protocol --manifest-path src-tauri/Cargo.toml
cargo build --release --locked --features custom-protocol --example qa_bridge --manifest-path src-tauri/Cargo.toml
python -B tests/desktop.py
# 生成驱动进程后，使用安装了 Python MCP SDK 1.x 的隔离环境运行
cargo build --release --locked --features custom-protocol --bin jobdesk --manifest-path src-tauri/Cargo.toml
python -B tests/mcp_client.py
# 设置 JOBDESK_QA_EXTENDED=1 后再次运行 tests/desktop.py 可覆盖桌面配对和定时搜岗选项
# 完整计时测试可在运行上一行前设置 $env:JOBDESK_QA_SLOW='1'
npm.cmd run tauri -- build --ci --bundles nsis
```

桌面测试需要 Python、PyMuPDF、Playwright 和 Edge。测试只使用虚构岗位、临时仓库和回环模型，主动阻止真实发件、官网和收件连接。前端构建会将 PDF 资源从锁定的包复制到 `public/pdf`，安装后在本机加载。不要在运行中的正式库上测试恢复。
