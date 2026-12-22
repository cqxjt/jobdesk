# WorkBuddy / Hy4 flash 岗位对照

本工具回放腾讯、蔚来、智元机器人上轮的 5,955 个公开岗位，回答“哪些岗位的判断变了”。原始标签仅用于对照，无法证明录用率、真实准确率或实时招聘状态。测试不发送申请，不给模型开放简历、消息、写正式库或修改权限的工具。

## 数据与流程

仓库仅含合成示例和程序，不含历史岗位、真实求职资料或回执。缺少配置时读取 profile.example.json。个人回放可将示例复制到 %LOCALAPPDATA%\JobdeskBench\profile.local.json。rules 只交给本机预筛程序，summary 会随岗位材料发给获准的模型，请只写允许分享的简短条件。两者须对应一致。本工具的批次条件与数量校验针对 2026 年底的固定样本，复用前需检查适用范围。

1. data.py 从历史公开快照读取 rank.json 和 interns.json。校验三家数量、官网链接、重复项、历史分类和 7 个重点岗位。历史答案保留在独立快照目录。
2. prepare.py 把无答案的数据送给 screen_catalog，再按本轮画像筛查。实习单列，正文缺失单列，明确的硬条件单独记理由。剩余岗位打乱顺序，提取两段任职要求，按每批 48 个岗位分组。岗位要求有截断，报告可以展开原文核对。
3. WorkBuddy 的 jobdesk 连接器用本机 Python 隔离模式启动 bridge.py，参数依次是评测目录和已安装的 jobdesk.exe。评测目录只需 manifest.json、initial.jsonl 和 packets.json。不要将 catalog.json 或用户目录当作 MCP 输入。实际工具只有 jobdesk_coverage、jobdesk_replay 和 jobdesk_vote。本轮用 snapshot-only 子命令绑定三份文件的摘要。该模式完全独立于个人数据库，不启动桌面查询进程，覆盖数只按快照统计，桌面版仅显示已处理的汇总数。其他未绑定快照的目录默认走桌面实时核验，需本人选择 **仅查询**。这两种模式不会在失败时自动切换。
4. 查验当前任务的模型、限免倍率和可用额度。只有确认 Hy4 flash 仍然免费时才准许一批。禁用其他模型、自动切换、子代理、外部工具和搜索。许可 10 分钟后自动失效，一旦出现积分扣费或限免提示变化，立即停止。此处的倍率来自操作员观察，MCP 无法从服务端核验账户计费，也无法给账户设置消费上限。没有经核实的可用额度时保持暂停。
5. 按照同批 ticket 和行号交回编码。拒绝跨批、错序、无效枚举和覆盖已有回执。每批按 receipt-NNN.json 记录。重启后从第一个无回执的批次继续。只有有效回执才计入 Hy4 成绩，收到题目但没有回执仍算未完成。
6. 本机 JobdeskBench/status.json 仅包含数量，不含岗位、地址或账号数据。工作台 0.3.2 的模型训练页仅在前台打开时每 5 秒更新。导出静态报告需重新运行 export，打开已有文件不会触发模型调用。

## 核对与续跑

在 jobdesk 项目根目录运行以下命令。$snapshot 指向匹配本轮清单和分批摘要的本地目录。不要在已有回执的目录重新生成试题。

```powershell
$run = "$env:LOCALAPPDATA/JobdeskBench/20261222"
$snapshot = "$env:USERPROFILE/Documents/jobdesk-benchmark/check3"
$report = "$env:USERPROFILE/Documents/jobdesk-benchmark/comparison.html"
python -B tools/hy4bench/runbook.py $run status
python -B tools/hy4bench/runbook.py $run export $snapshot $report
```

单批放行命令是 runbook.py 的 one 子命令，参数 --observed "Hy4 flash@0.00x"。该参数只应记录当时在 WorkBuddy 的真实观察。暂停使用 hold 子命令。两条命令均不会主动启动 WorkBuddy。桌面实时核验模式下临时连接失效时先暂停，再通过新任务核对新的连接码，勿沿用旧码。

## 开发验证

```powershell
python -B -m unittest discover -s tools/hy4bench -p "test_*.py"
python -B tools/hy4bench/integration.py
```

集成测试要求已构建 Windows release 主程序和 qa_bridge 示例，使用独立的虚构数据，不联系任何模型。运行 tests/desktop.py 并设置 JOBDESK_WIDE_ONLY=1 可检查只读进度组件的显示和轮询。以上结果只用于验证程序。
