# WorkBuddy / Hy4 flash 岗位对照

本工具回放腾讯、蔚来、智元机器人上轮的 5,955 个公开岗位，回答“哪些岗位的判断变了”。原始标签仅用于对照，无法证明录用率、真实准确率或实时招聘状态。测试不发送申请，不给模型开放简历、消息、写正式库或修改权限的工具。

## 数据与流程

仓库仅含合成示例和程序，不含历史岗位、真实求职资料或回执。缺少配置时读取 profile.example.json。个人回放可将示例复制到 %LOCALAPPDATA%\JobdeskBench\profile.local.json。rules 只交给本机预筛程序，summary 会随岗位材料发给获准的模型，请只写允许分享的简短条件。两者须对应一致。本工具的批次条件与数量校验针对 2026 年底的固定样本，复用前需检查适用范围。

模型请求生成时会再次遮盖摘要和旧题中的常见凭据、个人目录、邮箱、号码和带标签的联系方式。请提前检查摘要，未加标签的个人信息仍可能被分享。原始快照不会被改写。若新增脱敏导致历史摘要或回执核验不通过，请保留旧记录并另建一轮。GPT 子进程仅继承选定的系统环境，不传入外部 API 密钥或桥接凭据。

1. data.py 从历史公开快照读取 rank.json 和 interns.json。校验三家数量、官网链接、重复项、历史分类和 7 个重点岗位。历史答案保留在独立快照目录。
2. prepare.py 把无答案的数据送给 screen_catalog，再按本轮画像筛查。实习单列，正文缺失单列，明确的硬条件单独记理由。新输入保留完整批次和脱敏后的岗位正文，换行改为分隔符，保留英文词间空格。每批最多 48 岗且正文连同行号最多 9,000 字符。单岗超长会停止准备并提示回到原文复核。旧试题保持原样。新清单绑定当时的候选条件、判定规则及分类码摘要，条件变更后请另建评测。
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

## 已复核岗位的前后对照

在本机配置的 summary 中区分已通过的语言考试和实际使用能力、实习与项目经历、AI 辅助原型与独立编程。只写经过允许的简短条件。不要写姓名、联系方式、简历、岗位编号、历史分类或复核结论。

准备前核对原始回执。基线目录须有同一轮的 catalog.json、manifest.json、packets.json、results.jsonl 和 manual.json。回归覆盖全部有原文复核的模型结果，原来判对的岗位用来检查新误判。本地拦截单独检查。下面的命令在项目根目录运行，变量 $snapshot 和 $run 沿用上节的路径。每次换一个未使用的回归目录。

```powershell
$paired = Join-Path (Split-Path -Parent $run) ("regression-" + (Get-Date -Format "yyyyMMdd-HHmmss"))
python -B tools/hy4bench/regression.py prepare $snapshot $paired
python -B tools/hy4bench/runbook.py $run select-regression $paired
python -B tools/hy4bench/runbook.py $paired status
```

第二条命令用于客户端缓存旧目录的情况。选择仅在新连接生效，有效期一小时。原目录必须已完成且暂停，新目录必须是同级、绑定相同历史快照的隔离评测。选择本身不会放行。确认新连接的 snapshot_open 题量正确。只能在每批现场确认免费后，对 **$paired** 使用 one，核对回执与积分后 hold，禁止向旧目录放行。

```powershell
python -B tools/hy4bench/runbook.py $paired hold
python -B tools/hy4bench/runbook.py $run clear-selection
python -B tools/hy4bench/regression.py compare $snapshot $paired
```

compare 要求基线未变化、所有批次完整，按保留、复核、排除和资料不足四类逐岗比对，理由码在同类内变化不算误判。只以原文复核意见为参照。新结果不写入桌面总表。回归样本是预先选出的历史岗位，不能推算全部岗位的准确率。

如果要验证排除项，可在不同的新目录使用 `regression.py prepare $snapshot $audit --audit-of $paired`。它按首次回归的实际回执选取全部排除项，重新打乱顺序。新任务只看资格核验指令、候选条件和岗位正文。仍须逐批核验模型、额度和倍率，按上面的步骤选择、放行和关闭。使用 `regression.py compare $snapshot $audit --audit-of $paired` 比较该子集。两次都判排除才维持排除，有分歧只转待核。补测与首次回归的统计和回执独立，禁止把二者相加作为样本数。

## 使用现有 Codex 登录比较 GPT 初筛

仅对已经绑定、暂停的新版公开初筛快照运行。不会通过 WorkBuddy 请求 GPT。先准备好脱敏数据，确认本轮允许发送的候选条件和可用额度。每批使用独立临时目录、只读沙箱、结构化回执。程序关闭搜索、命令、应用、插件、记忆和子代理，禁用 API 密钥登录。模型请求会使用当前 Codex 账户的额度。以下命令不操作个人求职库。

```powershell
$scores = Join-Path (Split-Path -Parent $paired) ("scores-" + (Get-Date -Format "yyyyMMdd-HHmmss"))
python -B tools/hy4bench/gpt_screen.py $paired $scores --model both
python -B tools/hy4bench/gpt_screen.py $paired $scores --model both --verify-only
```

支持 `gpt-6-luna`、`gpt-6.3-astra`，仅使用 low。both 交替安排先后顺序，每组数据完全相同。单独运行时可以省略 --model，读取 profile.local.json 顶层的 screening 对象，字段为 model、effort 和 bundle。没有有效的本机首选就停止。--bundle 取 1 到 3，将连续小批合并为一个请求，最多 48 岗、27,000 字符。手动指定 --model 时默认不合并。不同分批方案用不同输出目录。

命令只在显式执行时请求模型。重复运行会核对已有回执中的输入摘要、岗位顺序和原始分类码，跳过已完成批次。--verify-only 不启动 Codex。工具拒绝缺号、重号、越界分类、工具调用和损坏回执，不自动换模型。当前配置独立于桌面端的自动搜岗、岗位评估和简历改写。不要把 Codex 的回执目录交给 WorkBuddy。

## 开发验证

```powershell
python -B -m unittest discover -s tools/hy4bench -p "test_*.py"
python -B tools/hy4bench/integration.py
```

集成测试要求已构建 Windows release 主程序和 qa_bridge 示例，使用独立的虚构数据，不联系任何模型。运行 tests/desktop.py 并设置 JOBDESK_WIDE_ONLY=1 可检查只读进度组件的显示和轮询。以上结果只用于验证程序。
