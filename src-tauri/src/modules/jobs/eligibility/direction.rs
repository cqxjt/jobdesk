//! Titles supply context only. A role needs actual work in the JD for promotion.
use super::*;

fn presales(s: &str) -> bool {
    rx!(r"售前|pre-?sales|销售解决方案|方案销售|销售技术支持|配合销售.{0,12}(?:演示|方案|拜访)").is_match(s)
        && !rx!(r"(?:无须|无需|非|不需|不含|不涉及|不负责|不用|不做).{0,8}(?:售前|销售)|与售前团队协作|对接售前团队").is_match(s)
}

pub(super) fn classify(c: &mut Check<'_>, input: &Input<'_>) -> (&'static str, bool) {
    let title = compact(input.title);
    let presale_title = presales(&title);
    let mut best = None;
    let mut duties = false;
    let mut in_duties = false;
    for raw in input
        .jd
        .split(['。', '；', ';', '\n', '\r', '！', '|'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let line = compact(raw);
        if line == title || line.strip_prefix("岗位名称：") == Some(title.as_str()) {
            continue;
        }
        if has(
            &line,
            &[
                "岗位职责",
                "工作职责",
                "工作内容",
                "职位描述",
                "主要职责",
                "工作描述",
                "职责描述",
                "岗位描述",
                "职责：",
                "职责:",
            ],
        ) {
            in_duties = true;
        }
        let end=rx!(r"任职要求|岗位要求|任职资格|任职条件|职位要求|加分项|专业要求|应聘要求|任职需求|学历要求").find(&line);
        let s = &line[..end.map_or(line.len(), |m| m.start())];
        let heading = in_duties;
        if end.is_some() {
            in_duties = false
        }
        if s.chars().count() < 4
            || has(
                s,
                &[
                    "职责待核",
                    "职责不详",
                    "工作内容待补",
                    "暂无详情",
                    "点击查看",
                    "详见附件",
                ],
            )
        {
            continue;
        }
        let action=rx!(r"负责|参与|推动|协助|跟进|整理|收集|撰写|制定|策划|梳理|协调|管理|组织|维护|执行|开展|完成|推进|优化|设计|搭建|跟踪|运营|迭代|调研|分析|提升|开发|输出|建设|监控|处理|支持|交付|调试|分配|拓展|拆解").is_match(s);
        let qualification=rx!(r"(?:需要|要求|必须|具备|熟悉|具有|熟练|掌握|有).{0,18}(?:能力|经验|背景|专业|技能|经历)|优先|加分项").is_match(s)
            && !has(s,&["负责","工作职责","岗位职责","工作内容"]);
        if qualification || !(action || heading && s.chars().count() >= 8) {
            continue;
        }
        if !action
            && rx!(r"^(?:岗位职责|工作职责|工作内容|职位描述|主要职责|岗位描述)[：:]?$").is_match(s)
        {
            continue;
        }
        duties = true;
        let (priority,dir,reason,at)=if presales(s) {
            (6,"excluded","工作内容涉及售前，按求职意向退出",s.find("售前").unwrap_or(0))
        } else if let Some(m)=rx!(r"机房|算力(?:资源)?(?:调度|分配|运维)|存储(?:资源)?分配|网络维护|服务器运维|网络运维|平台运维|系统运维|机柜|设备巡检|故障抢修").find(s){
            (5,"low","职责偏基础设施运维或资源分配",m.start())
        } else if let Some(m)=rx!(r"门店拓展|门店开发|网点开拓|门店选址|加盟招商|线下地推|陌生拜访|电话销售|销售指标|达成销售|销售业绩|销售产品|产品销售|推销产品|客户开发|销售签单|渠道招商|销售回款|门店管理|生产管理|仓储物流|行政事务").find(s){
            (5,"low","职责偏销售、门店或线下管理",m.start())
        } else if let Some(m)=rx!(r"污水|废水|固废|环评|污染治理|环境监测|环保工程|环保项目|排污").find(s){
            (5,"low","传统环保业务，降低优先级",m.start())
        } else if let Some(m)=rx!(r"产品(?:需求|分析|规划|策划|设计|优化|迭代|验证|运营|体验|原型|功能|经理|路线)|功能(?:设计|规划|迭代|验证)|需求(?:分析|拆解|文档|梳理|调研|评审)|原型(?:设计|验证)|用户(?:增长|行为|调研|研究|运营|反馈|需求|体验|留存|转化|画像|活跃)|增长(?:策略|运营)|(?:平台|电商|社区|社群|内容|活动|商业化|新媒体|短视频|游戏|线上|互联网|app|渠道|数据)运营|内容(?:策划|发布|制作|创作|分发|编辑|审核)|活动策划|商业化|广告变现|转化率|留存率|拉新促活|a/b测试|ai(?:应用|产品|工具|助手|原型)|大模型(?:应用|评测)|提示词|智能体(?:应用|搭建|评测)|互联网产品").find(s){
            (4,"match","具体职责涉及产品、运营、增长或非编程 AI 应用",m.start())
        } else if rx!(r"机器人|智能汽车|智能座舱|智能驾驶|车联网|海外|出海|跨境").is_match(s)
            && rx!(r"交付|培训|部署|验证|测试|运营|反馈|本地化|业务协调|业务支持|市场调研|用户服务|项目协调|客户成功").is_match(s){
            (3,"related","职责涉及智能汽车、机器人交付或海外业务",0)
        } else if c.rules.directions.split(['，',',','、','；',';','\n']).map(compact)
            .any(|k|k.chars().count()>=2 && !matches!(k.as_str(),"运营"|"产品"|"ai"|"平台"|"海外"|"互联网") && s.contains(&k)){
            (2,"match","具体工作内容命中当前优先方向",0)
        } else {
            (1,"unknown","工作内容与当前方向的关系需核实",0)
        };
        if best.is_none_or(|(score, _, _, _, _)| priority > score) {
            best = Some((priority, dir, reason, raw, at));
        }
    }
    if presale_title {
        c.record(
            "方向",
            "direction",
            Quote {
                field: "title",
                raw: input.title,
                at: 0,
            },
            "不看售前岗位",
            "标题明确为售前，按求职意向退出",
        );
        return ("excluded", duties);
    }
    if let Some((_, dir, reason, raw, at)) = best {
        c.record(
            "方向",
            "direction",
            Quote {
                field: "jd",
                raw,
                at,
            },
            "按工作对象、日常动作和当前优先方向判断",
            reason,
        );
        return (dir, duties);
    }
    ("unknown", false)
}
