# 智联招聘 · 只读扩展设计

当前 [清单](./manifest.json) 为 manual，网络权限为 none。智联平台关键词搜索和由智联承载的企业招聘专题分别管理。平台域名和子域均保留人工入口。

## 静态依据与取舍

- [AI-JobPilot v1.6.0 智联采集器](https://github.com/damingishere-coder/AI-JobPilot/blob/v1.6.0/chrome-extension/zhilian-modern-collector.js)分别组织卡片摘要、详情和读取失败。按[上游许可](https://github.com/damingishere-coder/AI-JobPilot/blob/v1.6.0/LICENSE)将它作为功能参考，不嵌入浏览器扩展、服务端或投递组件。
- [Career-Agent 的企业专题配置](https://github.com/mengxi111/career-agent/blob/33119d01917e1c6bdc0beab51ebd18439aef72b6/config.yaml#L976-L978)只能说明它登记了特定企业入口。不能用专题页的覆盖数衡量智联平台搜索。

## 后续接口

遵循[浏览器只读协议草案](../../../contracts/v1/browser-observation.schema.json)。用编号或规范化详情链接对齐卡片和职位正文。若职位切换、卡片重排或详情未到，保留待核标记，不能把上一条正文附给下一条。薪资、地点和经验要求保留原文。公司、标题、正文和来源通过统一校验后交给岗位模块。

查询词、城市、筛选条件和栏目共同决定检索范围。推荐流、登录后列表、关键词结果仅是局部观察，始终使用 authoritative=false。需要登录、验证、受限或页面结构变化时终止当前请求。没有权限读取其他页面、联系招聘方或投递。
