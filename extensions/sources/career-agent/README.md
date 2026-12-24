# Career Agent 接入设计

[接入清单](./manifest.json)版本为 `0.1.0`，模式为 `reserved`，运行时为 `none`。
默认无网络、数据库、个人画像、模型或投递权限。仅提供静态候选资料和设计，未导入上游程序。

## 版本与取舍

- 采用 mengxi111/career-agent [提交 33119d0](https://github.com/mengxi111/career-agent/commit/33119d01917e1c6bdc0beab51ebd18439aef72b6) 作为依据。[MIT 许可](https://github.com/mengxi111/career-agent/blob/33119d01917e1c6bdc0beab51ebd18439aef72b6/LICENSE)已随[本地参考资料](./reference/LICENSE)保留。
- [上游配置](https://github.com/mengxi111/career-agent/blob/33119d01917e1c6bdc0beab51ebd18439aef72b6/config.yaml)含 581 条入口记录，使用 35 种采集器标识。其中 187 条标记为北森，50 条标记为飞书。
- [离线筛选说明](./reference/README.md)按本机可识别的网址格式保留 [147 个候选](./reference/offline-candidates.json)，其中北森 142 个、飞书 5 个。分类依据与上游标签不同。
- 同一企业可有多个栏目。候选尚未联网核验或入库，不能据此统计已接入企业或可投岗位。
- 借鉴[采集器注册方式](https://github.com/mengxi111/career-agent/blob/33119d01917e1c6bdc0beab51ebd18439aef72b6/crawlers/__init__.py#L49-L62)与分栏目读取。保留实习、校招和社招原始范围，不接入个人画像、模型评分、推送、部署和投递模块。

## 计划接入方式

人工核对企业名称、招聘主体、原始入口与栏目。只把已审阅的公开来源交给现有适配器，不自动打开候选目录中的网址。
[统一岗位字段](https://github.com/mengxi111/career-agent/blob/33119d01917e1c6bdc0beab51ebd18439aef72b6/crawlers/base.py#L66-L91)按 [v1 协议](../../../src-tauri/src/contracts/source_v1.rs)组织。候选链接与实际职位记录分开保存。

| 上游字段 | Jobdesk 岗位字段与处理 |
| --- | --- |
| `company`、`title`、`city` | 对应同名字段，保留同岗多地的实际工作地点 |
| `jd_url`、`link_kind` | 详情地址写入 `source`。只有栏目地址时保留线索，不当作已找到独立职位 |
| `jd_raw`、`published_at` | 对应 `jd`、`source_date`。核对职责和任职条件是否完整，截断或缺项写入 `notes` 并标“待核” |
| `campaign_text`、`job_type` | 明确的批次写入 `batch`，招聘类型写入 `notes`，未披露薪资时 `pay` 留空 |
| [北森职位编号与职责字段](https://github.com/mengxi111/career-agent/blob/33119d01917e1c6bdc0beab51ebd18439aef72b6/crawlers/beisen.py#L109-L136) | 同源稳定编号写 `external_id`，`Duty` 和 `Require` 分段保留 |

## 变更与断点

1. [M01](../../../src-tauri/src/modules/search/mod.rs) 按入口和栏目记录 `scope`，逐页传递 `jobs`。`missing` 统计欠缺详情的条数，和历次清单中未再出现的岗位分开计算。
2. 已核对总数的清单按 `offset` 和 `total` 验证连续性，未证实全量时返回 `authoritative=false`，仅保留明确的同域续页 `next`。
3. [M02](../../../src-tauri/src/modules/jobs/catalog.rs) 比对岗位内容，保留变更版本和各来源证据。完整记录不能被残缺记录覆盖。岗位和进度同一事务提交，失败时从上次成功页继续。
4. 仅当所有已知来源各自连续两轮完整核查均缺失时才标记 `missing`，保留历史待查。页面受限、栏目变化或部分完成均不累加缺失次数。
