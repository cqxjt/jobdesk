# JobHunter 接入设计

[接入清单](./manifest.json)版本为 `0.1.0`，模式为 `reserved`，运行时为 `none`。
默认无网络、数据库、个人画像、模型或投递权限。本目录未导入上游代码、企业表或历史数据。

## 版本与覆盖核对

- 静态依据为 Bynlk/JobHunter [提交 4b5a690](https://github.com/Bynlk/JobHunter/commit/4b5a69010a98b3d80b408fd983c1c2dfa60788e4)，采用 [MIT 许可](https://github.com/Bynlk/JobHunter/blob/4b5a69010a98b3d80b408fd983c1c2dfa60788e4/LICENSE)，复用时保留版权和许可声明。
- [上游介绍](https://github.com/Bynlk/JobHunter/blob/4b5a69010a98b3d80b408fd983c1c2dfa60788e4/README.md#L36-L40)提到 198 家。[该版官网表](https://github.com/Bynlk/JobHunter/blob/4b5a69010a98b3d80b408fd983c1c2dfa60788e4/config/company_urls.json)实际有 140 行，按原值分别去重得到 86 个网址和 79 个名称。
- [接口配置](https://github.com/Bynlk/JobHunter/blob/4b5a69010a98b3d80b408fd983c1c2dfa60788e4/crawler/api_crawler.py#L24-L304)另列 12 家，可能与官网表重叠。两类数字均不能代表有效入口或在招企业数量。
- 优先核对企业公开列表、职位编号和分页语义。实习僧、国家大学生就业服务平台分别评估，平台线索不自动成为企业官网证据。
- 仅参考字段和分页设计。无需启动 Flask、浏览器自动化、接口探测程序或上游数据库。遇到登录和验证要求即暂停。

## 计划接入方式

按企业、栏目、批次拆分入口，把已核对的公开 HTTPS 页面登记为人工审阅候选。每个来源独立记录查到的范围。
[通用字段映射](https://github.com/Bynlk/JobHunter/blob/4b5a69010a98b3d80b408fd983c1c2dfa60788e4/crawler/api_crawler.py#L518-L580)和[国家平台字段](https://github.com/Bynlk/JobHunter/blob/4b5a69010a98b3d80b408fd983c1c2dfa60788e4/crawler/ncss_crawler.py#L189-L239)转换到 [v1 协议](../../../src-tauri/src/contracts/source_v1.rs)。

| 上游字段 | Jobdesk 岗位字段与处理 |
| --- | --- |
| `company_name`、`job_title`、`location` | 对应 `company`、`title`、`city`，多地点保留原文 |
| `job_url`、`source` | `source` 只写已核对的公开详情地址。渠道名称记入 `notes`，不猜拼详情链接 |
| `salary`、`publish_date` | 对应 `pay`、`source_date`。保留薪资范围和周期，未知留空 |
| `job_desc`、`education` | 合并职责、学历及要求到 `jd`。上游通用解析截取前 3,000 字，截断时须补原文或标记“待核” |
| `job_type`、`jobId` | 不凭职位名推断届别。明示批次写 `batch`，同源稳定的职位编号才写 `external_id` |

## 分页与恢复

1. 每次只处理 `Request.page` 对应的一页。单独核对每个入口的首个页码和每页条数，区分页码与已读条数。
2. `Page.offset` 等于该范围此前已核查条数，`total` 取官网清单总数，`scope` 固定企业和查询范围。`jobs` 仅含本页记录，`missing` 统计详情不完整的岗位。
3. 总数无证据时返回 `authoritative=false`，仅跟随明确同域 `next`。空响应、重复页、无法识别的结果或受阻均保留断点，不据此推断岗位下架。
4. [M01](../../../src-tauri/src/modules/search/mod.rs) 在 [M02](../../../src-tauri/src/modules/jobs/catalog.rs) 完成校验和去重后提交本页及进度。任何失败均不得跳页。以上为静态设计，未实测招聘平台。
