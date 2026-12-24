# 岗位搜索独立 QA

只在独立临时目录运行。仓库仅保留工具、数值自检和无标签合成用例。真实公开正文、标注、私有路径和逐条预测留在隔离目录。不得让开发或调参人员接触盲审正文、逐条预测和人工答案。原始程序决策、历史建议、合成用例均不能充当独立人工真值。

## 输入与冻结

命令从仓库根目录执行。示例中的环境变量由 QA 指向经审核的临时目录、离线公开归档及已核对 SHA256 的测试构建。确保 TEMP、TMP、TMPDIR 均落在 QA 目录。每次给新的输出目录，写入采用排他创建，避免覆盖先前证据。所有默认流程均离线，只有单独采集程序带显式开关时才读取已审查的公开首屏。

```powershell
$qa = $env:JOBDESK_SEARCH_QA
$env:TEMP = $qa
$env:TMP = $qa
$env:TMPDIR = $qa
$cli = 'tests/search_upgrade_qa.py'
python -B -X utf8 tests/search_upgrade_qa_test.py
python -B -X utf8 $cli prepare --archive $env:ARCHIVE --history $env:HISTORY --comparison $env:COMPARISON --history-day $env:HISTORY_DAY --exposed $env:EXPOSED --pool $env:POOL --out "$qa/frozen"
python -B -X utf8 $cli cohort --snapshot "$qa/control-pages" --out "$qa/control"
python -B -X utf8 $cli sample --frozen "$qa/frozen" --snapshots "$qa/fresh-pages" --seed $env:FIXED_SEED --size 200 --out "$qa/review"
```

- prepare 校对同一批 126 个 ID、六个争议 ID、HTML 中的静态 dataset、归档 catalog.json 和历史 manual.json。只解析数据，禁止运行 HTML。exposed 为已暴露岗位列表，pool 为旧版公开记录的 items 映射。日期采用 YYYY-MM-DD。生成固定、旧快照、合成输入、历史参考和已见哈希集合。脚本只保存必要公开字段并处理联系方式。
- 每个页面快照目录包含 summary.json 及其 rowsSHA256 校验的 rows.json。每条公开记录需 id、company、title、jd、source、channel、companyId、day、slot、tier，可附 city、batch、pay、source_date、deadline。cohort 只作诊断。sample 排除已知雇主、租户、URL、职责模板及调参采集日，排除当批重复与六字片段集合相似度至少 90% 的近重复。保留排除原因。按来源、租户、采集日期、批次及发布月份排序后在层内打乱、等距抽样。种子须在看预测前固定。实际不足 200 时原样报告缺口，禁止补采旧样或复制行。人工仍须核实别名、日期隔离、跨渠道代表性及遗漏的模板变体。
- search_upgrade_qa_collect.py 不带 --live 时只核对名单和准入。仅在另有明确授权、30 行名录与本地程序均经审查后，可用 --cohort、--sha256、--worker-sha256、--out、--live 开启公开只读单次采集。受限、跳转、要求验证或登录时停止。不要将现有用户数据目录或有登录态的浏览器交给脚本。

## 同批回放

```powershell
$env:CARGO_TARGET_DIR = $env:BRIDGE_BUILD
python -B -X utf8 $cli replay --inputs "$qa/frozen" --suite fixed --form notice --profile simulated --bridge-sha256 $env:BRIDGE_HASH --out "$qa/text/fixed"
python -B -X utf8 $cli replay --inputs "$qa/review" --suite blind --unlabelled-diagnostic --form notice --profile simulated --bridge-sha256 $env:BRIDGE_HASH --out "$qa/text/blind"
python -B -X utf8 tests/search_upgrade_qa_routes.py --frozen "$qa/frozen" --sample "$qa/review" --bridge-sha256 $env:BRIDGE_HASH --out "$qa/probes"
$env:CARGO_TARGET_DIR = $env:SCREEN_BUILD
python -B -X utf8 tests/search_upgrade_qa_screen.py --inputs "$qa/frozen" --bridge-run "$qa/text/fixed/run.json" --screen-sha256 $env:SCREEN_HASH --out "$qa/direct/fixed"
```

- 套件 fixed、challenge、archive 使用 frozen。cohort、blind 分别使用独立输出。--form legacy 为仅传选中条目，notice 同时传已有标题和原文。采集、预览和手工登记均在测试桥随机临时库内。传给被测系统的正文按白名单导出，用 .invalid 和匿名主体替换真实链接、企业名，拒绝缺行、重复行、外来行和文本变化。--profile bridge_fixture 为内置虚构规则，simulated 为合成规则。两者都不代表本人真实档案。--before 使用前轮同表单、同规则、同输入的 run.json。
- routes 在隔离库对比公告标题、元数据及连续行的解析，输入原文保持不变，控制组单独计数。它还将固定集中历史应排项逐条登记到一次性库，不读取外部配置，不触发投递。screen 使用另行提供的 screen_catalog，经标准输入输出直接验证 Job.refresh，核对规则和输入哈希。candidate 仅表示没有硬排，不能折算为资格匹配或主推荐。两条入口均无法证明真实官网已在招或原生清单已完整入库。
- 未经人工独审时，--unlabelled-diagnostic 只允许 QA 检查链路和缺失分布，输出不得进入 evaluate。盲审者只能看到 blind.json 和空白 annotation_template.json，不能接触预测目录。若任何候选或其同企业、同模板、同日期数据已被用于调参，须将受影响的样本移出正式验收。

## 人工核对与判分

另存已填标注，保留原模板。各行 id 与冻结输入一致，填写 reviewer、evidence、带时区 reviewedAt。resolution 取 confirmed 或 unresolved，后者须写 disagreement。qualification 取 eligible、review、exclude。intent、active、entry 各取 yes、no、unknown。published、deadline、salary 记录核实依据或 unknown。保留逐句分歧及原文证据，禁止用程序补齐人的结论。

独立复核负责人核定后另存 cert JSON，包含 sourceHash、labelsHash、reviewSource=human、reviewer、blindReview=true、independent=true、profileVersion。程序只核对一致性，不能替人签署独立声明。正式盲测必须先冻结标注并在 replay 命令中用 --labels 与 --cert 替代诊断开关，逐条答案不传入桥。evaluate --inputs <单个输入 JSON> --run <run.json> --labels <标注 JSON> --cert <复核 JSON> --out <结果 JSON> 计算单套指标，门槛未满足返回 2。固定与盲测必须分开判定。隔离公告路径或模拟档案会使真实来源及档案门槛保持未通过，严禁编辑结果绕过。

仅 quality.state 为 recommended 计入主推荐。所有未核实主推荐留在精度分母，待补与待核中的合适岗位仍计漏推。分母为零时报无样本。个人档案、真实来源证据、固定及盲测双方资格误排误放各为零、主推荐至少 50 条且精度至少 90%、召回至少 85%、核心证据 100% 均需独立核对。页面人工召回、企业职位链接逐字段抽核、连续七天产出、权限与退出、旧资料保护另行验收，单套脚本通过也不能授权扩容。
