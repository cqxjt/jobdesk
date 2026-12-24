# Hiring-Radar 接入设计

[接入清单](./manifest.json)版本为 `0.1.0`，模式为 `reserved`，运行时为 `none`。
默认无网络、数据库、个人画像、模型或投递权限。本目录只记录设计，未导入上游代码或名录。

## 版本与候选范围

- 静态依据为 [Hiring-Radar 2.0.0](https://github.com/simonlin1212/Hiring-Radar/blob/dae32964f9c3b7289a85eac8693225e5248e7c82/radar/__init__.py)，固定提交 `dae3296`。[MIT 许可](https://github.com/simonlin1212/Hiring-Radar/blob/dae32964f9c3b7289a85eac8693225e5248e7c82/LICENSE)要求保留版权和许可声明。
- [中国种子表](https://github.com/simonlin1212/Hiring-Radar/blob/dae32964f9c3b7289a85eac8693225e5248e7c82/parsers/companies.seed)含 157 个键，[内置配置](https://github.com/simonlin1212/Hiring-Radar/blob/dae32964f9c3b7289a85eac8693225e5248e7c82/radar/local.py#L16-L34)另有 13 个。合计飞书 78、Moka 81、北森 5、自建官网 6 个。
- 首选飞书和北森共 83 个候选配置。域名、租户名与实际招聘栏目需逐一核对，不能据此推算当前可访问的企业数。
- 自建官网按企业独立评估。暂不接入 Moka。未发现 BOSS 直聘或智联招聘的专用适配器。
- 全球企业目录由 [openroles 单独提供](https://github.com/simonlin1212/Hiring-Radar/blob/dae32964f9c3b7289a85eac8693225e5248e7c82/THIRD_PARTY_NOTICES.md#L36-L42)，数据使用 CC BY-SA 4.0。此方案不下载或分发该目录。
- [MCP 返回的 JD 会被截短](https://github.com/simonlin1212/Hiring-Radar/blob/dae32964f9c3b7289a85eac8693225e5248e7c82/radar/mcp.py#L69-L74)，[命令行断点续跑](https://github.com/simonlin1212/Hiring-Radar/blob/dae32964f9c3b7289a85eac8693225e5248e7c82/radar/cli.py#L172-L180)针对跨企业来源。中国官网按本机来源逐页保存。

## 计划接入方式

仅将已核对的名称、公开 HTTPS 入口放入 [v1 协议](../../../src-tauri/src/contracts/source_v1.rs) 的 `discovered`，每次至多 10 对。
候选需人工审阅。用户选定后，M01 按租户和栏目分配已有适配器，单次请求只读取一页，不启动第三方插件。

| [上游字段](https://github.com/simonlin1212/Hiring-Radar/blob/dae32964f9c3b7289a85eac8693225e5248e7c82/radar/schema.py) | Jobdesk 岗位字段与处理 |
| --- | --- |
| `company`、`title`、`location` | 对应 `company`、`title`、`city`，保留不同城市和招聘批次 |
| `url`、`id` | `source` 使用岗位详情页，仅对同源稳定编号写 `external_id`，不访问申请链接 |
| `jd`、`comp`、`date` | 对应 `jd`、`pay`、`source_date`，保留职责和条件原文，薪资不推定为固定月薪 |
| `type`、`dept` | 明示批次才填写 `batch`，用工类型和部门放 `notes`。条件缺失写“待核” |

## 覆盖和断点

1. `Page.jobs` 只收本页岗位，`missing` 统计详情不完整的条数。`scope` 固定为所选企业、栏目和批次。
2. 清单可枚举且总数明确时返回真实 `offset` 和 `total`。未证实覆盖时设置 `authoritative=false`，仅允许明确的同域 `next`。
3. [M01](../../../src-tauri/src/modules/search/mod.rs) 同一事务内通过 [M02](../../../src-tauri/src/modules/jobs/catalog.rs) 保存岗位及来源证据，并推进页码。清单变动、重复页或受阻时保留上次断点。
4. 上游配置存在只表明有候选。启用前需核对公开访问条件、首尾页、岗位编号及缺字段处理，本次未联网试采。
