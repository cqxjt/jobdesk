use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::io::{Cursor, Write};
use zip::{write::SimpleFileOptions, ZipWriter};

const URL: &str = "https://jobs.example.org/news/404";
const TABLE: &str = "岗位编号\t岗位名称\t岗位职责\t专业要求\n101\t产品助理\t整理用户反馈并跟踪验收\t专业不限\n102\t产品助理\t完成行业研究报告\t仅限统计学";
fn notice() -> Value {
    json!({"op":"search_notice_evidence","url":URL,"company":"示例集团",
         "text":"统一要求：本科及以上\n具体岗位见附件","captured_at":"2026-12-24 09:10:11",
         "attachments":[{"kind":"tsv","url":"https://jobs.example.org/files/roles.tsv","text":TABLE}]})
}

#[test]
fn scopes_columns_and_links_to_exact_lines_without_copying_the_other_major() {
    let report = handle(&notice()).unwrap();
    let a = &report["rows"][0];
    let b = &report["rows"][1];
    assert_eq!(report["complete"], true, "{report}");
    assert_eq!(a["fields"]["major"], "unrestricted");
    assert_eq!(b["fields"]["major"], "extracted");
    assert!(!a.to_string().contains("统计学"));
    assert!(!b.to_string().contains("不限"));
    assert!(!a["jd"].as_str().unwrap().contains("本科"));
    assert!(a["common_requirements"].as_str().unwrap().contains("本科"));
    let fact = b["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["field"] == "major")
        .unwrap();
    assert_eq!(fact["attachment"], 1);
    assert_eq!(fact["row"], 3);
    assert_eq!(fact["column"], 4);
    assert_eq!(fact["checkedAt"], "2026-12-24 09:10:11");
    assert_eq!(fact["source"], "https://jobs.example.org/files/roles.tsv");
    assert_eq!(fact["version"], report["attachments"][0]["version"]);
}

#[test]
fn ambiguous_target_never_falls_back_to_a_whole_table() {
    let n = notice();
    let mut item = json!({"source":URL,"company":"示例集团","title":"产品助理","jd":"汇总摘要",
        "notice_text":n["text"],"attachments":n["attachments"]});
    let ambiguous = for_job(&item);
    assert_eq!(ambiguous["complete"], false);
    assert_eq!(ambiguous["jd"], "");
    item["code"] = json!("102");
    item["jd"] = json!("工作职责：完成行业研究报告。专业要求：仅限统计学。");
    let second = for_job(&item);
    assert_eq!(second["complete"], true, "{second}");
    assert!(second["jd"].as_str().unwrap().contains("统计学"));
    assert!(!second.to_string().contains("不限"));
    item["code"] = json!("103");
    assert_eq!(for_job(&item)["complete"], false);
}

#[test]
fn paragraphs_stop_before_the_next_vacancy_and_distinguish_missing_from_unrestricted() {
    let text="招聘单位：示例研究所\n统一条件：本科及以上\n岗位名称：研究员\n岗位职责：整理样品记录并提交报告\n专业：物理学\n岗位名称：项目助理\n岗位职责：跟进验收与需求\n任职要求：熟练使用办公软件";
    let result = handle(&json!({"url":URL,"text":text})).unwrap();
    assert_eq!(result["rows"].as_array().unwrap().len(), 2);
    assert_eq!(result["rows"][1]["fields"]["major"], "not_stated");
    assert!(!result["rows"][1].to_string().contains("物理学"));
    let single = for_job(
        &json!({"company":"示例所","title":"岗位甲","source":URL,"jd":"岗位职责：整理资料并核实来源\n任职要求：本科及以上"}),
    );
    assert_eq!(single["complete"], true, "{single}");
    let short = for_job(
        &json!({"source":URL,"title":"岗位甲","company":"示例","jd":"摘要一行，只有名称与地点"}),
    );
    assert_eq!(short["complete"], false);
}

#[test]
fn unsupported_missing_partial_and_damaged_sources_cannot_pass() {
    let mut n = notice();
    for (files, status) in [
        (json!([]), "review"),
        (json!([{"kind":"png"}]), "unsupported"),
        (
            json!([{"kind":"pdf","pages":[TABLE,""],"expected_pages":3}]),
            "review",
        ),
        (json!([{"kind":"xlsx","data":"PRIVATE_MARKER"}]), "failed"),
    ] {
        n["attachments"] = files;
        let result = handle(&n).unwrap();
        assert_eq!(result["status"], status, "{result}");
        assert_eq!(result["complete"], false);
        assert!(!result.to_string().contains("PRIVATE_MARKER"));
        for row in result["rows"].as_array().unwrap() {
            assert_eq!(row["complete"], false);
        }
    }
    n["attachments"] = json!([{"kind":"pdf","pages":[TABLE],"expected_pages":1}]);
    let pdf = handle(&n).unwrap();
    assert_eq!(pdf["rows"][0]["evidence"][0]["page"], 1);
    assert_eq!(pdf["complete"], false);
    let j = json!({"source":URL,"title":"助理","company":"虚构","jd":"岗位职责：处理工作记录\n任职条件：详见附件"});
    assert_eq!(for_job(&j)["complete"], false);
}

fn office(name: &str, xml: &str) -> String {
    let mut z = ZipWriter::new(Cursor::new(Vec::new()));
    z.start_file(name, SimpleFileOptions::default()).unwrap();
    z.write_all(xml.as_bytes()).unwrap();
    STANDARD.encode(z.finish().unwrap().into_inner())
}

#[test]
fn detects_sparse_sheet_positions_and_merged_ranges() {
    let mut v = notice();
    for merged in ["", r#"<mergeCells><mergeCell ref="C7:C8"/></mergeCells>"#] {
        let xml = format!(
            r#"<worksheet><sheetData><row r="4"><c r="A4"><v>岗位名称</v></c><c r="B4"><v>职责</v></c><c r="C4"><v>专业</v></c></row><row r="7"><c r="A7"><v>招录助理</v></c><c r="B7"><v>整理应聘人员公开资料</v></c><c r="C7"><v>不限</v></c></row></sheetData>{merged}</worksheet>"#
        );
        v["attachments"] = json!([{"kind":"xlsx","data":office("xl/worksheets/sheet3.xml",&xml)}]);
        let r = handle(&v).unwrap();
        assert_eq!(r["complete"], merged.is_empty(), "{r}");
        let fact = &r["rows"][0]["evidence"][0];
        assert_eq!(fact["sheet"], "sheet3.xml");
        assert_eq!(fact["row"], 7);
    }
}

#[test]
fn rejects_extra_paths_and_credential_links() {
    assert!(handle(&json!({"url":URL,"text":"岗位","path":"sample.docx"})).is_err());
    assert!(handle(&json!({"url":"https://example.org/?token=secret","text":"公告"})).is_err());
    assert!(
        handle(&json!({"url":URL,"attachments":[{"kind":"docx","path":"example.docx"}]})).is_err()
    );
}

#[test]
fn numbered_sections_keep_positions_and_stop_before_admin_text() {
    let body="一、招聘岗位及人数：\n项目执行岗，1人\n二、岗位职责：\n1. 跟进项目验收与反馈。\n2. 核对项目报告。\n三、应聘条件\n1. 本科及以上学历。\n2. 专业不限。\n四、报名方式\n请提交资料";
    let result = handle(&json!({"url":URL,"company":"示例","text":body})).unwrap();
    let row = &result["rows"][0];
    assert_eq!(row["complete"], true, "{result}");
    assert_eq!(row["title"], "项目执行岗");
    assert_eq!(row["fields"]["major"], "unrestricted");
    assert_eq!(row["fields"]["education"], "extracted");
    assert_eq!(row["evidence"][1]["row"], 4);
    assert_eq!(row["evidence"][2]["row"], 5);
    assert!(!row.to_string().contains("请提交资料"));
}
#[test]
fn malformed_rows_blank_cells_and_conflicts_cannot_become_unrestricted() {
    for (table, reason) in [
        (
            "岗位\t职责\t专业\n助理\t负责项目调研\t财务管理\n产品经理\t分析产品定位",
            "列数",
        ),
        (
            "岗位\t职责\t专业\n助理\t负责项目调研\t财务管理\n产品经理\t分析产品定位\t",
            "空白",
        ),
        (
            "岗位\t职责\t专业\t专业要求\n助理\t负责项目调研\t财务管理\t不限",
            "重复",
        ),
    ] {
        let result = handle(&json!({"url":URL,"company":"示例","text":table})).unwrap();
        assert_eq!(result["complete"], false, "{reason} {result}");
        if reason == "空白" {
            assert!(!result["rows"][1].to_string().contains("财务管理"));
        }
        if reason == "重复" {
            assert_eq!(result["rows"][0]["fields"]["major"], "conflict");
        }
    }
    let mut n = notice();
    n["text"] = json!("统一要求：仅限计算机相关专业\n具体岗位见附件");
    let r = handle(&n).unwrap();
    assert_eq!(r["rows"][0]["fields"]["major"], "conflict");
    assert_eq!(r["rows"][0]["complete"], false);
    let item = json!({"source":URL,"company":"示例","title":"助理",
        "jd":"工作职责：跟进工单并核实完成情况。任职要求：本科及以上，并非专业不限，经验不限，仅限应届生。"});
    let j = for_job(&item);
    assert_ne!(j["fields"]["major"], "unrestricted");
    assert_eq!(j["fields"]["experience"], "unrestricted");
    assert!(j["jd"].as_str().unwrap().contains("应届生"));
}
#[test]
fn repeated_headers_and_csv_quoted_lines_do_not_shift_coordinates() {
    let file="岗位名称,职责,专业\r\n助理,\"梳理需求,协助开发\r\n核对进度\",统计学\r\n岗位名称,专业,职责\r\n客户经理,不限,整理走访记录";
    let v = json!({"url":URL,"company":"示例","attachments":[{"kind":"csv","text":file}]});
    let r = handle(&v).unwrap();
    assert_eq!(r["complete"], true, "{r}");
    assert_eq!(r["rows"].as_array().unwrap().len(), 2);
    assert_eq!(r["rows"][0]["evidence"][1]["row_end"], 3);
    assert_eq!(r["rows"][1]["evidence"][1]["row"], 5);
    assert_eq!(r["rows"][1]["fields"]["major"], "unrestricted");
    assert!(!r["rows"][1].to_string().contains("统计学"));
    let invalid =
        handle(&json!({"url":URL,"attachments":[{"kind":"csv","text":"岗位,专业\n助理,\"不限"}]}))
            .unwrap();
    assert_eq!(invalid["status"], "failed");
}

#[test]
fn word_tables_and_sheet_boundaries_are_independent() {
    let xml = r#"<document><tbl><tr><tc><p><t>岗位</t></p></tc><tc><p><t>专业</t></p></tc><tc><p><t>工作内容</t></p></tc></tr><tr><tc><p><t>秘书</t></p></tc><tc><p><t>中文</t></p></tc><tc><p><t>整理报表与归档</t></p></tc></tr></tbl></document>"#;
    let mut n = notice();
    n["attachments"] = json!([{"kind":"docx","data":office("word/document.xml",xml)}]);
    let result = handle(&n).unwrap();
    assert_eq!(result["complete"], true, "{result}");
    assert_eq!(result["rows"][0]["evidence"][1]["row"], 2);
    assert_eq!(result["rows"][0]["evidence"][1]["column"], 2);
    let mut z = ZipWriter::new(Cursor::new(vec![]));
    for (sheet, xml) in [
        (
            "1",
            r#"<worksheet><row r="1"><c r="A1"><v>岗位</v></c><c r="B1"><v>职责</v></c><c r="C1"><v>专业</v></c></row></worksheet>"#,
        ),
        (
            "4",
            r#"<worksheet><row r="5"><c r="A5"><v>助理</v></c><c r="B5"><v>汇总调研结果</v></c><c r="C5"><v>不限</v></c></row></worksheet>"#,
        ),
    ] {
        z.start_file(
            format!("xl/worksheets/sheet{sheet}.xml"),
            SimpleFileOptions::default(),
        )
        .unwrap();
        z.write_all(xml.as_bytes()).unwrap();
    }
    n["attachments"] =
        json!([{"kind":"xlsx","data":STANDARD.encode(z.finish().unwrap().into_inner())}]);
    let result = handle(&n).unwrap();
    assert_eq!(result["rows"], json!([]));
    assert_eq!(result["complete"], false);
}

#[test]
fn malformed_or_missing_files_invalidate_otherwise_valid_rows() {
    let mut n = notice();
    n["text"] = json!("具体岗位见附件1和附件2");
    assert_eq!(handle(&n).unwrap()["complete"], false);
    n["attachments"]
        .as_array_mut()
        .unwrap()
        .push(json!({"kind":"docx","data":"bad"}));
    let report = handle(&n).unwrap();
    assert_eq!(report["status"], "failed");
    assert_eq!(report["rows"][0]["complete"], false);
    let selected = json!({"source":URL,"company":"示例集团","title":"产品助理","code":"101"});
    assert_eq!(for_job_in(&selected, &report)["complete"], false);
    let mut wrong = selected.clone();
    wrong["source"] = json!("https://jobs.example.org/other");
    assert_eq!(for_job_in(&wrong, &report)["jd"], "");
}

#[test]
fn labelled_fields_separate_proof_from_unrelated_titles_and_profile() {
    let row = for_job(
        &json!({"company":"示例","title":"内容运营","source":URL,"profile":"NEVER_COPY",
        "jd":"工作职责：负责用户反馈分析和产品迭代。任职要求：本科及以上，专业不限，经验不限，必须熟练使用 Python 编程。"}),
    );
    assert_eq!(row["complete"], true, "{row}");
    assert_eq!(row["fields"]["major"], "unrestricted");
    assert_eq!(row["fields"]["education"], "extracted");
    assert_eq!(row["fields"]["skills"], "extracted");
    assert!(!row.to_string().contains("NEVER_COPY"));
    assert!(row["jd"].as_str().unwrap().contains("Python"));
    assert_eq!(row["captured_at"], "");
    assert_eq!(row["evidence"][0]["checkedAt"], "");
}

#[test]
fn per_file_conditions_do_not_leak_or_validate_an_edited_omission() {
    let v = json!({"url":URL,"company":"示例","text":"统一要求：本科及以上\n岗位见附件",
    "attachments":[
        {"kind":"txt","text":"统一条件：仅限光学专业\n岗位名称：实验员\n岗位职责：负责实验报告数据校对\n任职要求：具备光谱检测技能"},
        {"kind":"tsv","text":"岗位\t岗位职责\t专业要求\n运营\t跟踪项目反馈\t专业不限"}
    ]});
    let r = handle(&v).unwrap();
    assert_eq!(r["complete"], true, "{r}");
    assert!(!r["rows"][1].to_string().contains("光学"));
    assert!(r["rows"][0]["common_requirements"]
        .as_str()
        .unwrap()
        .contains("光学"));
    let mut item = json!({"title":"实验员","source":URL,"company":"示例","jd":"岗位职责：负责实验报告数据校对\n任职要求：专业不限"});
    let wrong = for_job_in(&item, &r);
    assert_eq!(wrong["complete"], false);
    assert_eq!(wrong["fields"]["requirements"], "conflict");
    item["jd"] = json!("工作职责：负责实验报告数据校对。任职资格：具备光谱检测技能。");
    let right = for_job_in(&item, &r);
    assert_eq!(right["complete"], true, "{right}");
    assert_eq!(
        right["evidence"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["scope"] == "common")
            .count(),
        2
    );
    assert!(!right.to_string().contains("专业不限"));
}
#[test]
fn aggregate_counts_and_unstructured_pdf_pages_are_not_job_evidence() {
    let mut n = notice();
    n["text"] = json!("一、招聘岗位\n生产岗位12个，管理岗位3个。\n详见附件");
    let pages = "岗位职责\n".to_owned() + &"无法分列的断行\n".repeat(130);
    n["attachments"] = json!([{"kind":"pdf","expected_pages":1,"pages":[pages]}]);
    let r = handle(&n).unwrap();
    assert_eq!(r["status"], "review");
    assert_eq!(r["rows"], json!([]));
}
#[test]
fn a_job_specific_basic_heading_never_becomes_a_common_requirement() {
    let text="岗位名称：资料整理\n职责：文件分类与归档\n基本条件：限档案学专业\n岗位名称：物料清点\n职责：清点物料明细\n基本条件：专业不限";
    let r = handle(&json!({"company":"示例","url":URL,"text":text})).unwrap();
    assert_eq!(r["common_requirements"], "");
    assert_eq!(r["rows"].as_array().unwrap().len(), 2);
    assert!(!r["rows"][1].to_string().contains("档案学"));
    assert!(!r["rows"][0].to_string().contains("专业不限"));
}

#[test]
fn metadata_belongs_to_the_current_job_and_does_not_end_its_sections() {
    let content="岗位名称：流程专员\n工作性质：全职\n所属部门：流程管理部\n工作地点：成都\n工作职责：跟进项目节点和问题反馈\n任职要求：本科及以上，专业不限";
    let n = json!({"url":URL,"company":"合成单位","text":content});
    let report = handle(&n).unwrap();
    let row = &report["rows"][0];
    assert_eq!(row["complete"], true, "{report}");
    assert_eq!(row["city"], "成都");
    assert_eq!(row["fields"]["major"], "unrestricted");
    assert!(row["jd"].as_str().unwrap().contains("工作性质：全职"));
    assert!(row["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["row"] == 5 && f["field"] == "duties"));
    let item = json!({"company":"合成单位","title":"流程专员","source":URL,"jd":content});
    assert_eq!(for_job(&item)["complete"], true);
}

#[test]
fn metadata_and_deadlines_cannot_borrow_conditions_from_adjacent_or_empty_sections() {
    let text="岗位名称：岗位甲\n工作性质：全职\n截止提示：已截止\n\n岗位名称：岗位乙\n职位性质: 实习\n工作职责：准备现场统计资料\n任职要求：仅限统计学专业\n截止时间：2027-05-05\n\n岗位名称：岗位丙\n工作性质：\n岗位职责：\n\n任职要求：本科\n岗位名称：岗位丁\n工作性质：全职\n工作职责：汇总每周进度并归档\n任职要求：专业不限";
    let r = handle(&json!({"url":URL,"company":"合成单位","text":text})).unwrap();
    let rows = r["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 4, "{r}");
    assert_eq!(rows[0]["complete"], false);
    assert!(!rows[0].to_string().contains("统计"));
    assert_eq!(rows[1]["complete"], true, "{}", rows[1]);
    assert!(rows[1]["jd"].as_str().unwrap().contains("2027-05-05"));
    assert!(!rows[1].to_string().contains("全职"));
    assert_eq!(rows[2]["complete"], false);
    assert!(!rows[2].to_string().contains("归档"));
    assert_eq!(rows[3]["complete"], true);
    assert!(!rows[3].to_string().contains("统计学"));
    assert!(!rows[3].to_string().contains("2027-05-05"));
}

#[test]
fn inline_first_duty_accepts_numbered_continuations_before_requirements() {
    for second in [
        "2、参与产品设计。",
        "2. 参与产品设计。",
        "（2）参与产品设计。",
        "二、参与产品设计。",
        "• 参与产品设计。",
    ] {
        let text=format!("岗位名称：业务助理\n工作性质：全职\n工作经验：不限\n工作地点：成都 招聘人数：1人\n岗位职责：1、跟进需求调研。\n{second}\n任职要求：1、大学本科。\n2、专业不限。");
        let report = handle(&json!({"url":URL,"company":"合成单位","text":text})).unwrap();
        let row = &report["rows"][0];
        assert_eq!(row["complete"], true, "{second}: {row}");
        assert_eq!(row["fields"]["experience"], "unrestricted");
        assert_eq!(row["fields"]["major"], "unrestricted");
        assert!(row["evidence"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["field"] == "duties" && e["row"] == 6 && e["text"] == second));
        assert_eq!(row["city"], "成都");
        assert!(row["jd"].as_str().unwrap().contains("大学本科"));
    }
}

#[test]
fn numbered_role_headings_stop_numbered_duties_without_merging_majors() {
    for heading in ["2、岗位名称：研究专员", "二、研究专员", "岗位二：研究专员"]
    {
        let text=format!("1、岗位名称：运营助理\n工作性质：全职\n岗位职责：1、收集反馈\n2、参与产品设计。\n任职要求：仅限设计学专业\n{heading}\n工作性质：实习 工作地点：武汉\n岗位职责：\n1. 跟进研究进度\n2. 整理项目数据\n任职要求：统计学专业");
        let result = handle(&json!({"url":URL,"company":"合成单位","text":text})).unwrap();
        let rows = result["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 2, "{heading} {result}");
        assert_eq!(rows[0]["complete"], true);
        assert_eq!(rows[1]["complete"], true);
        assert_eq!(rows[1]["title"], "研究专员");
        assert_eq!(rows[1]["city"], "武汉");
        assert!(!rows[1].to_string().contains("设计学"));
        assert!(!rows[0].to_string().contains("统计学"));
        assert!(!rows[0].to_string().contains("研究专员"));
    }
}

fn page_sample() -> Value {
    // Written in column order per row. Page text, independently, is sorted by baseline.
    let mut cells = vec![];
    let mut put = |x: i32, y: i32, text: &str| {
        cells.push(json!({"x":x,"y":y,"width":12,"text":text}));
    };
    for (i, label) in ["序号", "单位名称", "岗位名称", "岗位职责", "专业要求"]
        .iter()
        .enumerate()
    {
        put(i as i32 * 40, 200, label);
    }
    for (y, id, unit, major) in [(150, "1", "实验室", "光学"), (80, "2", "事务中心", "哲学")]
    {
        put(0, y, id);
        put(40, y, unit);
        put(80, y, "助理");
        put(120, y + 10, "开展调研");
        put(120, y - 10, "制作周报");
        put(160, y, major);
    }
    let page="序号\t单位名称\t岗位名称\t岗位职责\t专业要求\n开展调研\n1\t实验室\t助理\t光学\n制作周报\n开展调研\n2\t事务中心\t助理\t哲学\n制作周报";
    json!({"url":URL,"text":"岗位见附件","attachments":[{"kind":"pdf","expected_pages":1,"pages":[page],"cells":[cells]}]})
}

#[test]
fn pdf_uses_paint_order_and_independent_line_positions_for_review_only() {
    let r = handle(&page_sample()).unwrap();
    assert_eq!(r["rows"].as_array().unwrap().len(), 2, "{r}");
    assert_eq!(r["attachments"][0]["pages"][0]["rows"], 2);
    let first = &r["rows"][0];
    assert_eq!(first["complete"], false);
    assert!(!first.to_string().contains("哲学"));
    assert!(!r["rows"][1].to_string().contains("光学"));
    let duty = &first["evidence"][3];
    assert_eq!(duty["text"], "开展调研制作周报");
    assert_eq!(duty["page"], 1);
    assert_eq!(duty["column"], 4);
    assert_eq!(duty["row"], 2);
    assert_eq!(duty["row_end"], 4);
    let item = json!({"company":"事务中心","source":URL,"title":"助理"});
    let chosen = for_job_in(&item, &r);
    assert!(chosen["jd"].as_str().unwrap().contains("哲学"));
    assert!(!chosen.to_string().contains("光学"));
}

#[test]
fn pdf_drops_ambiguous_pages_with_actionable_page_numbers() {
    for bad in 0..5 {
        let mut n = page_sample();
        let a = &mut n["attachments"][0];
        match bad {
            0 => a["cells"][0][10]["x"] = json!(120), // text collides with duty
            1 => a["cells"][0].as_array_mut().unwrap().swap(10, 16), // adjacent majors swapped in paint order
            2 => a["cells"][0][8]["width"] = json!(55),              // no gutter
            3 => a["pages"][0] = json!("另一页原文"),
            _ => a["cells"][0] = json!([]),
        }
        let r = handle(&n).unwrap();
        assert_eq!(r["rows"], json!([]), "{bad} {r}");
        assert_eq!(r["complete"], false);
        assert_eq!(r["attachments"][0]["pages"][0]["page"], 1);
        assert!(r["attachments"][0]["reasons"]
            .to_string()
            .contains("第 1 页"));
    }
    let mut n = page_sample();
    n["attachments"][0]["expected_pages"] = json!(2);
    let r = handle(&n).unwrap();
    assert_eq!(r["attachments"][0]["pages"][1]["page"], 2);
    assert_eq!(r["attachments"][0]["pages"][1]["rows"], 0);
    assert!(r["rows"]
        .as_array()
        .unwrap()
        .iter()
        .all(|row| row["complete"] == false));
}

#[test]
fn parenthesized_title_suffix_is_part_of_the_title_and_keeps_degree_proof() {
    for (label, suffix) in [
        ("岗位名称：", "（结构设计）"),
        ("职位名称：\n", "(材料分析)"),
    ] {
        let title = "合成设备研发岗";
        let text=format!("{label}{title}\n{suffix}\n工作性质：全职\n岗位职责：核对设备负载和样件记录\n学历：硕士及以上\n岗位名称：项目助理\n工作职责：整理入库记录\n学历：本科");
        let n = json!({"url":URL,"company":"示例单位","text":text});
        let report = handle(&n).unwrap();
        let row = &report["rows"][0];
        assert_eq!(row["complete"], true, "{row}");
        assert_eq!(row["title"], format!("{title}{suffix}"));
        assert_eq!(row["fields"]["education"], "extracted");
        assert!(row["jd"].as_str().unwrap().contains("硕士及以上"));
        let e = &row["evidence"][0];
        assert_eq!(e["row_end"].as_u64(), e["row"].as_u64().map(|n| n + 1));
        assert_eq!(e["quote"], format!("{title}\n{suffix}"));
        for sep in ["", "\n"] {
            let item = json!({"title":format!("{title}{sep}{suffix}"),"company":"示例单位","source":URL,
                "jd":"岗位职责：核对设备负载和样件记录\n学历：硕士及以上"});
            let selected = for_job_in(&item, &report);
            assert_eq!(selected["complete"], true, "{selected}");
            assert!(!selected.to_string().contains("本科"));
        }
        assert!(!report["rows"][1].to_string().contains("硕士"));
    }
}
#[test]
fn parenthesized_requirement_or_number_is_never_a_title_suffix() {
    for next in [
        "（学历：硕士及以上）",
        "（二）",
        "（仅限电气专业）",
        "\n（隔行补充）",
    ] {
        let text=format!("岗位名称：助理\n{next}\n岗位职责：填写工时记录\n任职要求：专科\n岗位名称：产品专员\n岗位职责：检查产品性能\n任职资格：本科");
        let result = handle(&json!({"url":URL,"company":"示例","text":text})).unwrap();
        assert_eq!(result["rows"][0]["title"], "助理");
        assert_eq!(result["rows"][1]["title"], "产品专员");
        assert!(!result["rows"][1].to_string().contains("硕士"));
    }
}

#[test]
fn prose_round_trips_every_numbered_or_unmarked_continuation() {
    for prefix in [
        "2、",
        "",
        "②",
        "２﹒",
        "2）",
        "·",
        "• ",
        "－",
        "\u{200b}",
        "【跟进】",
    ] {
        let jd=format!("工作性质：全职\n学历：本科\n工作经验：不限\n岗位职责：1、负责产品迭代。\n{prefix}跟踪用户反馈。\n任职要求：本科及以上，专业不限，必须熟练使用 Python 编程。");
        let item = json!({"company":"虚构企业","title":"产品运营","source":URL,"jd":jd});
        let report=handle(&json!({"url":URL,"company":item["company"],"text":format!("岗位名称：产品运营\n{jd}")})).unwrap();
        for row in [for_job_in(&item, &report), for_job(&item)] {
            assert_eq!(row["complete"], true, "{row}");
            assert_eq!(row["jd"], jd);
            assert_eq!(row["fields"]["skills"], "extracted");
            assert_eq!(row["fields"]["experience"], "unrestricted");
            assert_eq!(row["fields"]["major"], "unrestricted");
        }
    }
}

#[test]
fn multiple_breaks_and_mixed_headings_preserve_the_last_restriction() {
    let jd="工作性质：全职\n工作经验：不限\n岗位职责：负责收集验证需求。\n跟进客户反馈。\n【执行细节】\n·完成现场复核；\n\u{200b}补全测试记录。\n【任职要求】本科及以上。\n·专业不限。\n【技能细项】\n②熟练使用办公软件。\n\u{200b}必须熟练使用 Python 编程。\n截止日期：2027-03-04\n所属部门：项目部";
    let report=handle(&json!({"url":URL,"company":"合成单位","text":format!("岗位名称：运营专员\n{jd}\n岗位名称：资料专员\n岗位职责：归档公开资料。\n任职要求：仅限文秘专业。")})).unwrap();
    let rows = report["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["complete"], true, "{}", rows[0]);
    assert_eq!(rows[0]["jd"], jd);
    let proof = rows[0]["evidence"].as_array().unwrap();
    assert!(proof.iter().any(|e| e["field"] == "requirements"
        && e["row"] == 13
        && e["text"].as_str().unwrap().contains("Python")));
    assert!(!rows[1].to_string().contains("Python"));
    assert!(!rows[0].to_string().contains("文秘"));
    assert_eq!(rows[0]["fields"]["deadline"], "extracted");
}

#[test]
fn a_prefix_before_an_inline_heading_must_not_disappear() {
    let text="岗位名称：验证员\n岗位职责：梳理需求。\n复核交付记录；任职条件: 本科及以上。\n必须能独立编写代码。截止时间：2027年5月10日";
    let r = handle(&json!({"company":"合成公司","url":URL,"text":text})).unwrap();
    let row = &r["rows"][0];
    assert_eq!(row["complete"], true, "{row}");
    let jd = row["jd"].as_str().unwrap();
    assert!(jd.contains("复核交付记录"));
    assert!(jd.contains("必须能独立编写代码"));
    assert!(row["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["field"] == "requirements" && e["row"] == 4));
}

#[test]
fn implicit_role_changes_and_unknown_metadata_cannot_join_two_jobs() {
    for heading in [
        "【岗位名称】测绘助理",
        "测绘助理",
        "·岗位名称：测绘助理",
        "\u{200b}职位名称：测绘助理",
    ] {
        let text=format!("岗位名称：行政专员\n岗位职责：编排会议日程\n整理文档。\n任职要求：仅限中文专业。\n{heading}\n工作性质：全职\n岗位职责：核实坐标并编制底图\n任职要求：仅限测绘专业。");
        let r = handle(&json!({"company":"合成公司","url":URL,"text":text})).unwrap();
        let rows = r["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 2, "{heading} {r}");
        assert_eq!(rows[1]["title"], "测绘助理");
        assert!(!rows[0].to_string().contains("测绘"));
        assert!(!rows[1].to_string().contains("中文"));
    }
    let r=handle(&json!({"company":"合成公司","url":URL,"text":"岗位名称：项目专员\n学历：本科\n岗位职责：跟进项目执行\n未知分组：原文边界不清\n任职要求：必须熟练使用 Python 编程。"})).unwrap();
    assert_eq!(r["rows"][0]["complete"], false);
    assert!(r["rows"][0]["jd"].as_str().unwrap().contains("Python"));
}

#[test]
fn requirement_continuations_keep_programming_gate_and_trailing_metadata_verbatim() {
    for prefix in [
        "",
        "· ",
        "③ ",
        "3）",
        "０４．",
        "\u{200b}",
        "【任职补充】\n",
        "【能力要求】\n中英文资料阅读。\n·",
    ] {
        let jd=format!("工作经验：不限\n岗位职责：汇总项目材料。\n任职要求：专业不限\n{prefix}必须具备 Python 编程能力。\n发布时间：2027-04-01\n截止时间：2027-05-01");
        let item = json!({"source":URL,"company":"合成集团","title":"项目分析专员","jd":jd});
        let report = handle(
            &json!({"url":URL,"company":"合成集团","text":format!("岗位名称：项目分析专员\n{jd}")}),
        )
        .unwrap();
        let selected = for_job_in(&item, &report);
        assert_eq!(selected["jd"], jd, "prefix={prefix} {selected}");
        assert_eq!(selected["complete"], true);
        assert!(selected["evidence"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["text"]
                .as_str()
                .unwrap()
                .contains("必须具备 Python 编程能力。")));
        assert_eq!(selected["fields"]["skills"], "extracted");
        assert_eq!(for_job(&item)["jd"], jd);
    }
}

#[test]
fn bullet_before_inline_metadata_and_unrecognized_job_markers_are_not_swallowed() {
    let text="岗位名称：核算专员\n工作职责：汇总成本记录。\n任职要求：专业不限\n2、必须具备 Python 编程能力；截止日期：2027-06-01\n【岗位 B】\n岗位职责：跟踪文件签收。\n任职要求：只限档案学。";
    let r = handle(&json!({"url":URL,"company":"测试单位","text":text})).unwrap();
    let first = &r["rows"][0];
    assert!(first["jd"]
        .as_str()
        .unwrap()
        .contains("2、必须具备 Python 编程能力"));
    assert!(!first.to_string().contains("档案学"));
    assert!(!first.to_string().contains("文件签收"));
    assert_eq!(r["complete"], false);
}

#[test]
fn text_before_a_second_inline_field_is_preserved_on_the_original_line() {
    for prefix in ["2、", "", "·", "②", "\u{200b}"] {
        let tail = format!("{prefix}必须熟练使用 Python 编程；技能：熟练使用办公软件。");
        let jd = format!("工作经验：不限\n岗位职责：跟踪用户反馈。\n任职要求：专业不限\n{tail}");
        let r = handle(
            &json!({"url":URL,"company":"合成单位","text":format!("岗位名称：产品运营\n{jd}")}),
        )
        .unwrap();
        let row = &r["rows"][0];
        assert_eq!(row["complete"], true, "{row}");
        assert_eq!(row["jd"], jd, "同一行原文须同时包含前后条款");
        let evidence = row["evidence"].as_array().unwrap();
        assert!(evidence.iter().any(|e| e["field"] == "requirements"
            && e["row"] == 5
            && e["text"]
                .as_str()
                .unwrap()
                .contains("必须熟练使用 Python 编程")));
        assert!(evidence
            .iter()
            .any(|e| e["field"] == "skills" && e["row"] == 5 && e["text"] == "熟练使用办公软件。"));
        let selected = for_job_in(
            &json!({"source":URL,"title":"产品运营","company":"合成单位","jd":jd}),
            &r,
        );
        assert_eq!(selected["complete"], true);
        assert_eq!(selected["jd"], jd);
    }
}
#[test]
fn a_preceding_clause_without_an_open_section_cannot_be_discarded_as_metadata() {
    let text="岗位名称：产品运营\n岗位职责：跟踪用户反馈。\n工作性质：全职\n2、必须熟练使用 Python 编程；技能：熟练使用办公软件。";
    let report = handle(&json!({"url":URL,"company":"合成单位","text":text})).unwrap();
    let row = &report["rows"][0];
    assert_eq!(row["complete"], false);
    assert!(row["jd"]
        .as_str()
        .unwrap()
        .contains("必须熟练使用 Python 编程"));
    assert!(row["jd"].as_str().unwrap().contains("熟练使用办公软件"));
}

#[test]
fn an_unlabelled_requirement_after_metadata_remains_visible_but_unconfirmed() {
    let text="岗位名称：研发助理\n工作经验：不限\n岗位职责：整理需求数据\n任职要求：专业不限\n工作性质：全职\n必须具备 Python 编程能力\n岗位名称：行政专员\n工作职责：整理文书档案\n学历：本科";
    let report = handle(&json!({"url":URL,"company":"合成单位","text":text})).unwrap();
    let first = &report["rows"][0];
    assert_eq!(first["complete"], false);
    assert_eq!(first["fields"]["scope"], "conflict");
    assert!(first["jd"]
        .as_str()
        .unwrap()
        .contains("必须具备 Python 编程能力"));
    assert!(!report["rows"][1].to_string().contains("Python"));
}

#[test]
fn legacy_official_criteria_survive_the_notice_wrapper_and_standalone_job() {
    for lead in [
        "官网工作年限：一年以上工作经验",
        "官网学历要求：本科及以上\n官网工作年限：5-7 年工作经验",
        "官网学历要求：硕士及以上\n官网经验要求：两年以上工作经验",
        "官网经验门槛：三年以上工作经验",
        "官网工作年限：工作年限不限",
    ] {
        let jd =
            format!("{lead}\n岗位职责：\n1.跟踪产品需求和用户反馈。\n任职要求：\n1.沟通能力强。");
        let mut item = json!({"source":URL,"company":"示例公司","title":"运营专员","jd":jd});
        let r = handle(
            &json!({"op":"search_notice_evidence","url":URL,"company":item["company"],
            "text":format!("岗位名称：运营专员\n{jd}")}),
        )
        .unwrap();
        let preview = &r["rows"][0];
        assert_eq!(preview["jd"], jd, "{r}");
        assert_eq!(preview["complete"], true, "{r}");
        assert_eq!(
            preview["fields"]["experience"],
            if lead.contains("不限") {
                "unrestricted"
            } else {
                "extracted"
            }
        );
        for (i, line) in lead.lines().enumerate() {
            let (label, text) = line.split_once('：').unwrap();
            let tag = if label.contains("学历") {
                "education"
            } else {
                "experience"
            };
            assert!(preview["evidence"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["field"] == tag
                    && e["label"] == label
                    && e["text"] == text
                    && e["row"] == i + 2
                    && e["scope"] == "job"));
        }
        assert_eq!(for_job(&item)["jd"], jd);
        item["jd"] = preview["jd"].clone();
        assert_eq!(for_job_in(&item, &r)["jd"], jd);
        assert_eq!(r["common_requirements"], "");
    }
}

#[test]
fn official_criteria_are_scoped_to_their_own_job_and_never_filled_down() {
    let t="岗位名称：甲岗位\n官网学历要求：硕士\n官网工作年限：一年以上工作经验\n岗位职责：检查需求记录\n任职要求：专业不限\n岗位名称：乙岗位\n官网学历要求：本科\n官网工作年限：工作年限不限\n岗位职责：整理设备资料\n任职要求：专业不限\n岗位名称：丙岗位\n岗位职责：建立工业档案\n任职要求：专业不限";
    let r = handle(&json!({"url":URL,"company":"合成单位","text":t})).unwrap();
    let rows = r["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["fields"]["experience"], "extracted");
    assert_eq!(rows[1]["fields"]["experience"], "unrestricted");
    assert_eq!(rows[2]["fields"]["experience"], "not_stated");
    assert!(!rows[1].to_string().contains("一年以上"));
    assert!(!rows[0].to_string().contains("工作年限不限"));
    assert!(!rows[2].to_string().contains("官网"));
    assert_eq!(r["common_evidence"], json!([]));
}
