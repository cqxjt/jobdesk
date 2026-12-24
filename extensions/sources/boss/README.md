# BOSS 直聘 · 只读扩展设计

当前 [清单](./manifest.json) 为 manual，网络权限为 none。平台域名及其子域在通用网页解析之前匹配。本轮不安装浏览器扩展，也不读取登录状态。

## 静态依据与取舍

- [Career-Ops-CN 的扫描入口](https://github.com/pa1nrui1/career-ops-cn/blob/main/boss-scan.mjs) 将检索条件与登录中断分开处理。优先参考查询、分页和异常状态，后续若移植代码应保留[原许可](https://github.com/pa1nrui1/career-ops-cn/blob/main/LICENSE)与版权声明。账号会话、简历、聊天和发送动作留在上游。
- [AI-JobPilot v1.6.0 的列表读取](https://github.com/damingishere-coder/AI-JobPilot/blob/v1.6.0/chrome-extension/boss-search-collector.js)和[浏览器清单](https://github.com/damingishere-coder/AI-JobPilot/blob/v1.6.0/chrome-extension/manifest.json)表明列表、详情和沟通能力可以区分。项目使用[非商业许可](https://github.com/damingishere-coder/AI-JobPilot/blob/v1.6.0/LICENSE)。工作台只参考字段与交互流程，独立实现只读部分。

## 后续接口

使用[独立浏览器协议草案](../../../contracts/v1/browser-observation.schema.json)。用户选择公开职位页及查询条件，宿主绑定当前页面、来源、请求编号和有效期，仅向浏览器发出一次读取请求。切换站点、过期或锁定后停止。浏览器保持自己的登录态，不向工作台返回 Cookie、会话令牌、聊天或简历。

岗位卡片的公司、标题、地点和薪资原文对应 company、title、city、pay。职位编号与无私人参数的详情链接用于确定岗位身份；仅有公司和标题时不做同名合并。详情原文放 jd，缺失时标注待核。只读取当前可见范围，不能累加下架次数。

本轮没有浏览器连接、账号操作或后台自动访问。后续只在平台允许的访问范围内开发。
