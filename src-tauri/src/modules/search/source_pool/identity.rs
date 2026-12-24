//! Keep source IDs (one URL), employer IDs (one known recruiting subject)
//! and exclusion aliases separate. No name fragments or whole ATS domains.
use super::*;

const TENCENT: &[&str] = &["腾讯", "腾讯校招", "Tencent"];
const SERES: &[&str] = &["赛力斯", "赛力斯集团", "赛力斯集团股份有限公司"];
const DESAY: &[&str] = &["德赛西威", "惠州市德赛西威汽车电子股份有限公司"];

fn tenant(url: &str, host: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| u.domain() == Some(host))
}

fn group(name: &str, url: &str) -> &'static [&'static str] {
    let name = name.trim();
    // Both public portals name 赛力斯集团股份有限公司 (2026-12-24).
    // The misspelling only refers to this employer on this exact tenant.
    if SERES.contains(&name) || (name == "塞力斯" && tenant(url, "sokon.zhiye.com")) {
        SERES
    } else if TENCENT.iter().any(|n| n.eq_ignore_ascii_case(name)) {
        TENCENT
    } else if DESAY.contains(&name) {
        DESAY
    } else {
        &[]
    }
}

pub(super) fn canonical<'a>(name: &'a str, url: &str) -> &'a str {
    group(name, url).first().copied().unwrap_or(name.trim())
}

pub(in super::super) fn company_id(name: &str, url: &str) -> String {
    let key = normalize(canonical(name, url));
    if key.is_empty() {
        return format!("unverified:{}", hash(url.as_bytes()));
    }
    format!("company:{}", hash(key.as_bytes()))
}

pub(in super::super) fn aliases(name: &str, url: &str) -> Vec<String> {
    let mut aliases = vec![name.to_owned()];
    let mut add = |n: &str| {
        if n != name {
            aliases.push(n.to_owned());
        }
    };
    let names = group(name, url);
    for n in names {
        add(n);
    }
    if names == SERES && tenant(url, "sokon.zhiye.com") {
        add("塞力斯");
    }
    // The old Beisen entry redirected on 2026-12-24. Its truncated label is
    // an exclusion guard on the two catalog entries only, never an ID merge.
    if name == "惠州市德赛西威汽车" && tenant(url, "desaysv.zhiye.com") {
        for n in DESAY {
            add(n);
        }
    } else if names == DESAY && tenant(url, "yesv-desaysv.jobs.feishu.cn") {
        add("惠州市德赛西威汽车");
    }
    aliases
}

pub(in super::super) fn blocked(index: &lifecycle::Index, name: &str, url: &str) -> bool {
    // Index::blocked uses aliases above, plus lifecycle URL tombstones.
    index.blocked(name, url)
}
