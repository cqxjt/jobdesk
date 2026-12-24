use super::*;
#[test]
fn wide_no_false_exclusions_or_merged_batches() {
    let rules = Rules::default();
    for jd in ["未列明985院校要求", "网传只招985", "未明确计算机专业要求"] {
        assert_eq!(screen("产品助理", jd, &rules).level, "candidate", "{jd}");
    }
    assert_eq!(screen("产品助理", "仅限985院校", &rules).level, "exclude");
    let mut j = Job {
        company: "甲".into(),
        title: "客户支持".into(),
        city: "上海".into(),
        source: "https://example.org/position/101/detail".into(),
        ..Default::default()
    };
    let mut other = j.clone();
    other.source = "https://example.org/position/102/detail".into();
    assert!(!j.duplicate(&other));
    other.source = "https://channel.example.org/position/888/detail".into();
    assert!(j.duplicate(&other));
    j.batch = "2026 春招".into();
    other.batch = "2027 春招".into();
    assert!(!j.duplicate(&other));
}
#[test]
fn html_job_must_keep_separate_hard_requirements() {
    for description in [
        "专业不限\n必须掌握 Python",
        "<p>专业不限</p><p>必须掌握 <b>Python</b></p>",
        "专业不限<br>必须掌握 Python",
    ] {
        let data = serde_json::json!([{"title":"AI 应用","description":description}]);
        let row = feeds::extract_jobs("https://example.org/", "示例", &data.to_string())
            .unwrap()
            .remove(0);
        assert_eq!(
            screen(&row.title, &row.jd, &Rules::default()).level,
            "exclude",
            "{}",
            row.jd
        );
    }
}
#[test]
fn starts_in_review_without_sending() {
    let desk = Workspace::default();
    assert_eq!(desk.mode, "review");
    assert!(!desk.can_dispatch("unseen"));
}
#[test]
fn matching_needs_hard_and_soft_rules() {
    let rules = Rules::default();
    assert_eq!(
        screen("AI 产品运营", "本科，专业不限，会 Python 优先", &rules).level,
        "candidate"
    );
    assert_eq!(
        screen("运营专员", "要求熟练掌握 Python 编程", &rules).level,
        "exclude"
    );
    assert_eq!(screen("售前", "限计算机相关专业", &rules).level, "exclude");
}
