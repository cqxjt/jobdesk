# 求职工作台 · VS Code 式架构与开源项目接入方案

2026-12-23　|　0.5.0 本机架构　|　[存储、运行状态和回退说明](模块架构-0.5.0.md)

**采用 Tauri、Rust、React 和单个 SQLite 组成的模块化桌面应用。** 核心管理任务和授权，采集程序在独立进程中运行。新增同类企业优先登记公开入口，新增招聘系统单独实现适配器。更换采集器时，岗位、简历和投递记录继续由原模块保管。

依据为用户提供的[原设计讨论](https://chatgpt.com/share/6b2b8266-ac50-83e8-917b-574904d88164)及本地源码。原讨论中的两份文档名称已核对，文件正文未能单独取回。下文把设计、已落盘源码和未来接入项分开记录。

## 1. 四层如何配合

```mermaid
flowchart TD
  W["Workbench · 页面、导航、操作确认"] -->|显式命令| C["Core · 权限、任务、事务、状态"]
  C --> S["M01 搜索 · 来源与调度"]
  S --> H["Extension Host · 校验声明、限时、取消、单页子进程"]
  H --> E["Extensions · 腾讯、北森、飞书、结构化页面"]
  H -. "预留只读协议" .-> B["BOSS / 智联 · 当前仅人工核查"]
  E -->|单页回执| S
  S -->|观察记录与覆盖范围| J["M02 岗位 · 去重、证据、版本"]
  J --> A["M03 分析"]
  M["M04 材料"] -->|授权的个人条件| A
  M -->|指定材料版本| D["M05 投递 · 本人确认"]
  A -->|供复核的判断| D
  D -->|已核实的记录| T["M06 跟踪"]
  T -. "复盘反馈" .-> A
```

| 层 | 本次落在什么位置 | 当前边界 |
| --- | --- | --- |
| Workbench 工作台 | `src/main.tsx`、`src/workbench/pages.tsx`、`src/search/ExtensionInventory.tsx` | 显式页面表、搜索页按需加载、页面级错误边界与重试。来源管理可查看、停用与恢复单个内置扩展配置。数据安全页展示运行与变更状态。导航与后台会话留在外层。 |
| Core 核心 | `src-tauri/src/service.rs`、`core/extensions.rs`、`vault.rs` | 管理锁定、事务、分区存储、变更通知与任务资源。M01 管理自己的命令清单，避免误接管旧的模型设置命令。 |
| Extension Host 扩展宿主 | `src-tauri/src/core/extension_host.rs`、`contracts/source_v1.rs` | 一页一个短时进程，同一可执行文件的专用入口。通过标准输入输出交换 JSON，支持停止、超时和大小上限。 |
| Extensions 扩展 | `extensions/sources/*/manifest.json`、`src-tauri/src/public_search/registry.rs` | 10 个独立声明。宿主只认构建时登记的驱动。新增原生驱动仍需编译。没有插件商店、任意命令执行或热加载。 |

后端表格中的相对路径以 `src-tauri/src/` 为起点。进程隔离可以减少崩溃传播，不能替代操作系统级权限隔离。本版不会启动下载的第三方程序。本地评分、模型结果解析、DOCX 处理及离线浏览器回执校验共用 `core/process.rs`。模型请求仍由原有连接发起，不会因启用本地评分而自动调用模型。

## 2. 六个业务模块如何分工

| 模块 | 唯一负责的数据 | 向其他模块提供什么 | 当前状态 |
| --- | --- | --- | --- |
| M01 搜索 | 企业入口、来源计划、批次、断点、回执 | 已核实范围的原始岗位观察、候选来源 | 搜索中心已单独管理，旧流程仍保留 |
| M02 岗位 | 统一身份、版本、来源证据、疑似下架状态 | 可检索的岗位与本页变化计数 | 公开目录与正式岗位独立，正式岗位逐条加密，按内容变化写入 |
| M03 分析 | 匹配报告、分类、评分、证据和反馈 | 基于指定岗位版本的评估 | 规则、反馈、研究记录和判断单独加密。子进程只返回解析结果或分数 |
| M04 材料 | 个人资料、经历、附件、简历版本 | 获授权的画像和具体材料版本 | 独立保存画像、版本与岗位绑定。DOCX 在子进程处理 |
| M05 投递 | 本人批准、投递任务、提交结果及凭证 | 可核实的投递事实 | 单独保存投递快照、授权和凭证关联。仍由本人批准，没有向搜索开放投递接口 |
| M06 跟踪 | 消息、笔面试、录用和复盘 | 处理进展及反馈 | 独立管理日程、消息和跟进状态。邮件不能单独改变投递事实 |

四层描述程序怎样运行，六个模块描述数据由谁管理。两个维度同时适用。当前先将 M01 与 M02 的交接改为明确的 `ObservedPage → Delta`。同一笔事务写入岗位版本、来源证据、分页进度与回执，出错时整页回滚。`core/events.rs` 在同一事务中记录变更，提交后可按序读取，保留最近 1,024 条。

数据库继续使用现有加密机制。搜索记录与个人资料分开保存。停用采集程序不会删除已保存的岗位。当前旧备份仍不迁移搜索缓存和策略，已送入正式岗位库的内容按原流程备份。旧数据库会在首次打开前经校验、加密副本留存和事务迁移进入 v2。开发验收仅用了临时合成库。

## 3. 怎样实现广撒网

**企业官网按企业清单扩大覆盖，招聘平台按检索条件扩大覆盖。两路数据统一交给 M02。**

| 来源 | 采用方式 | 覆盖与去重 |
| --- | --- | --- |
| 企业官网与通用招聘系统 | 先录入企业、栏目、网址，试采后再启用。读取全部公开岗位，本地检索可重复使用。 | 先按站点与原生职位编号识别。同一入口连续两次完整清单缺失，且其他来源也无近期记录，才提示疑似下架。 |
| BOSS 直聘、智联招聘 | 未来采用本人授权的只读浏览器扩展，逐个平台绑定来源、查询、城市、页码和请求编号。 | 只记录实际观察到的职位。关键词结果与推荐流无法证明全站覆盖。不得根据搜索缺席判断下架。 |
| 高校公告、国央企公告 | 只提取企业、招聘批次、公告、截止时间和官方入口，先进入候选池。 | 公告与具体岗位分开，转载保留原始证据，不能直接作为招聘有效性证明。 |

当前有 5 个内置声明，分别为腾讯校招、腾讯社招、北森、飞书和结构化页面。BOSS 与智联是 2 个人工入口。Hiring-Radar、JobHunter、Career-Agent 是 3 个预留参考项。内置描述的是程序具备适配器，各企业当前能否访问仍需实测。

## 4. 13 个上游项目的使用决策

静态查看项目源码、说明或许可证。以下优先级按对当前搜索目标的贡献排序。除注明的候选数据和许可外，未复制上游程序或安装其依赖。

| 优先级 | 项目及依据 | 采用方式 | 许可记录与取舍 |
| --- | --- | --- | --- |
| P0 | [Career-Agent](https://github.com/mengxi111/career-agent/blob/33119d01917e1c6bdc0beab51ebd18439aef72b6/config.yaml) | 提取 147 个干净的候选入口，参考采集器注册、分页和失联处理。先交给现有北森与飞书适配器。 | [MIT](https://github.com/mengxi111/career-agent/blob/33119d01917e1c6bdc0beab51ebd18439aef72b6/LICENSE) 随参考目录保留。跳过模型、部署、推送及投递。 |
| P0 | [Hiring-Radar](https://github.com/simonlin1212/Hiring-Radar/blob/dae32964f9c3b7289a85eac8693225e5248e7c82/radar/local.py) | 补充招聘系统识别。中国配置中的 78 个飞书、5 个北森仅供交叉核对。MCP 摘要不能替代完整职位原文。 | [代码 MIT](https://github.com/simonlin1212/Hiring-Radar/blob/dae32964f9c3b7289a85eac8693225e5248e7c82/LICENSE)。[外部 openroles 目录](https://github.com/simonlin1212/Hiring-Radar/blob/dae32964f9c3b7289a85eac8693225e5248e7c82/THIRD_PARTY_NOTICES.md)另有授权，本轮不引入。 |
| P0 | [JobHunter](https://github.com/Bynlk/JobHunter/blob/4b5a69010a98b3d80b408fd983c1c2dfa60788e4/crawler/api_crawler.py) | 将 12 组企业接口规则拆为企业适配设计，优先核实列表、详情、分页。官网清单中 86 个不同网址另行核对。 | [MIT](https://github.com/Bynlk/JobHunter/blob/4b5a69010a98b3d80b408fd983c1c2dfa60788e4/LICENSE)。不启动上游 Web 服务，不把网址数和企业数相加。 |
| P0 | [Career-Ops-CN](https://github.com/pa1nrui1/career-ops-cn/blob/main/boss-scan.mjs) | BOSS 只读扫描的首选代码参考。采用查询范围、停止原因和人工恢复的思路。 | [MIT](https://github.com/pa1nrui1/career-ops-cn/blob/main/LICENSE)。排除账号持久化、沟通、填表与发送脚本。 |
| P0 | [AI-JobPilot v1.6.0](https://github.com/damingishere-coder/AI-JobPilot/blob/v1.6.0/chrome-extension/manifest.json) | 智联首选流程参考，BOSS 交叉对照。区分职位卡片、详情、进度回执，独立设计浏览器只读协议。 | [专用非商业许可](https://github.com/damingishere-coder/AI-JobPilot/blob/v1.6.0/LICENSE)。不打包原扩展、不移植投递执行器。 |
| P1 | [Campus-Radar](https://github.com/ruyi1/campus-radar/blob/main/scrapers/__init__.py) | 参考校招来源分组和公司内职位编号。通用解析失败时逐站评估。 | 未确认根目录许可，限设计参考。 |
| P1 | [Campus-Jobs-Scraper](https://github.com/hunhunzhang/Campus-Jobs-Scraper) | 参考字节、美团等校招网站的分页、列表和详情分工。 | 未确认根目录许可，限设计参考。 |
| P1 | [国央企校招追踪](https://github.com/jimmyrob2814-tyc/track-cn-soe-campus-jobs-generic) | 参考官方证据、截止时间及公告复核，先形成线索再归入岗位。 | [MIT](https://github.com/jimmyrob2814-tyc/track-cn-soe-campus-jobs-generic/blob/main/LICENSE)。不沿用上游个人条件。 |
| P1 | [Job-Radar](https://github.com/Wenshuishi0528/job-radar-wechat-formal) | 参考校招公告去重、批次和新鲜度。 | [CC BY-NC 4.0](https://github.com/Wenshuishi0528/job-radar-wechat-formal/blob/main/LICENSE)。仅做功能参考。 |
| P2 | [Career-Radar](https://github.com/eatdrop/career-radar) | M03 参考匹配证据与反馈过滤，保留原文和人工复核。 | [MIT](https://github.com/eatdrop/career-radar/blob/main/LICENSE)。不放入采集任务。 |
| P2 | [JobSpy](https://github.com/speedyapply/JobSpy) | 面向海外平台时参考统一职位字段；当前上游支持列表不含 BOSS、智联。 | [MIT](https://github.com/speedyapply/JobSpy/blob/main/LICENSE)。暂不引入 Python 依赖。 |
| P2 | [Job-Ops](https://github.com/DaKheera47/job-ops) | 参考多渠道流程与任务可见性。 | [许可含 Commons Clause](https://github.com/DaKheera47/job-ops/blob/main/LICENSE)，仅做交互参考。 |
| P2 | [DSH-Career-OS](https://github.com/zikang-chen/DSH-Career-OS) | 参考面板、任务和本地资料的关系，继续沿用自己的数据所有权。 | 未确认根目录许可，不引入外部工作区。 |

许可列只说明本次查到的上游文件及本项目采用方式。再分发具体代码或名录前，需核对对应提交、依赖及数据本身的授权。

## 5. 浏览器扩展怎样接入

[AI-JobPilot 的浏览器清单](https://github.com/damingishere-coder/AI-JobPilot/blob/v1.6.0/chrome-extension/manifest.json)同时包含职位采集与其他交互功能。工作台只允许预览局部职位信息和停止原因。授权、回执验证及撤销已有本地实现。浏览器端尚未接入，平台仍需人工核查。

1. 本人选定平台和查询范围。本地宿主检查一次性请求及 120 秒有效期。未来浏览器端还必须核对当前页面域名。登录态只留在原浏览器。
2. 以 [BOSS 列表模块](https://github.com/damingishere-coder/AI-JobPilot/blob/v1.6.0/chrome-extension/boss-search-collector.js)和[智联卡片模块](https://github.com/damingishere-coder/AI-JobPilot/blob/v1.6.0/chrome-extension/zhilian-modern-collector.js)为字段参考，分别读取卡片摘要与详情，按职位编号或来源链接核对。详情不全时留待人工复核。
3. 浏览器仅回传公开职位字段及状态，不接收工作台数据库、密钥、简历或个人画像。返回页固定标记为局部观察。遇到登录、验证、权限或页面变化立即停止。
4. M01 核对请求编号、来源与页码，再交给 M02。查询和采集本身不触发模型评分、打招呼或投递。
5. 若某平台仅能提供公开企业专题，将其登记为独立来源，不把专题能力登记成整个平台的搜索能力。

## 6. 数据、开发分工与迁移顺序

| 工作 | 独立维护位置 | 集成约束 |
| --- | --- | --- |
| 架构与宿主 | `src-tauri/src/core/`、`contracts/v1/`、`src-tauri/src/contracts/` | 维护声明、版本、权限、通用超时与通信。无网站业务选择器。 |
| 企业适配与平台扩展 | `extensions/sources/<id>/`、`src-tauri/src/public_search/` | 对每个适配器保留来源、许可、范围和字段说明。站点变化只更新对应驱动。 |
| 批次与调度 | `src-tauri/src/modules/search/` | 维护来源与计划，不生成简历。受阻状态与没有招聘结果分开。 |
| 岗位与证据 | `src-tauri/src/modules/jobs/` | 控制去重、版本、缺失计数和显式导入，不发起网络请求。 |
| 工作台界面 | `src/workbench/`、`src/search/` | 展示状态、收集决策，页面重试不重复提交操作。 |

**接入顺序**

1. 利用已整理的 142 个北森和 5 个飞书候选，按企业主体、租户及栏目复核，优先机器人、智能制造、AI 应用与汽车。先做来源去重，避免与旧名单重复。候选资料与应用配置分开保管。
2. BOSS 和智联共用一次性授权与只读消息格式，插件各自处理页面字段。先完成按关键词与城市采集、暂停和恢复。浏览器扩展完成之前仍由本人核查。
3. 通过 JobHunter、Campus-Radar 等补充有实际缺口的企业官网和校招站。公开公告保留截止时间与原始链接。
4. 在现有模块存储和变更通知上继续做逐岗增量分析。当前相同评分输入可复用上次成功结果，尚未按每条岗位建立独立评分缓存。

**验收范围与后续复核**

- 入口受阻、工作进程退出、扩展清单错误、单个页面渲染失败时，其他页面和已保存岗位仍可访问。
- 同一岗位多入口、同名不同编号、缺详情、跨页重叠、断点重开、栏目变化和空清单分别核对。
- BOSS 与智联分别验证搜索范围、可读岗位数、详情完整度、登录中断、授权撤销和错误页处理。运行结果须区分真实访问与离线样例。
- 测量首次发现企业数、去重后新增岗位数、有效岗位比例、单位时间新增量、人工复核量及模型调用量。重复访问成功不等于新增覆盖。
- 未验证前保持现有安装与正式资料不变。当前源码中的扩展目录与候选池不代表已安装或已接通。

## 7. 文件索引

以下路径均以仓库根目录为起点。

- [v1 接口说明](../../contracts/v1/README.md) · [浏览器草案](../../contracts/v1/browser-observation.schema.json)
- [采集扩展目录](../../extensions/sources/README.md) · [注册表](../../src-tauri/src/public_search/registry.rs) · [扩展宿主](../../src-tauri/src/core/extension_host.rs)
- [Hiring-Radar](../../extensions/sources/hiring-radar/README.md) · [JobHunter](../../extensions/sources/job-hunter/README.md) · [Career-Agent](../../extensions/sources/career-agent/README.md)
- [BOSS 接入设计](../../extensions/sources/boss/README.md) · [智联接入设计](../../extensions/sources/zhaopin/README.md)
- [候选目录](../../extensions/sources/career-agent/reference/offline-candidates.json) · [上游许可](../../extensions/sources/career-agent/reference/LICENSE)
