"""Isolated fixtures for the packaged MV3 page reader, host ticket and catalog."""
from pathlib import Path
import json
import tempfile
from playwright.sync_api import sync_playwright
from architecture_offline import example, bridge

ROOT = Path(__file__).resolve().parents[1] / "extensions/browser"
SITES = {"boss": "zhipin.com", "zhaopin": "zhaopin.com", "51job": "51job.com",
         "liepin": "liepin.com", "lagou": "lagou.com", "nowcoder": "nowcoder.com",
         "shixiseng": "shixiseng.com", "enterprise": "jobs.example.org"}

# Public detail URLs and employer lookalikes, without fetching any of them.
LINKS = {
    "boss": ("/job_detail/FAKE_123.html", "/gongsi/FAKE_123.html"),
    "zhaopin": ("https://jobs.zhaopin.com/CC123456789J000001.htm", "https://company.zhaopin.com/CC123456789.htm"),
    "51job": ("https://jobs.51job.com/chongqing/123456789.html", "https://jobs.51job.com/all/coSAMPLE.html"),
    "liepin": ("/job/123456789.shtml", "/company/123456789/"),
    "lagou": ("/jobs/12345678.html", "/gongsi/12345678.html"),
    "nowcoder": ("/jobs/detail/12345", "/jobs/company/12345"),
    "shixiseng": ("/intern/inn_TEST123", "/com/com_TEST123"),
    "enterprise": ("/positions/detail?positionId=TEST42", "/employers/TEST42"),
}


def check_links(page, reader, options, kind, root):
    detail, employer = LINKS[kind]
    expected = detail if detail.startswith("https://") else "https://" + root + detail

    def read(body):
        page.set_content('<article class="joblist-item job-card">' + body + '</article>')
        return page.evaluate(reader, options)

    # Reproduce a visible title rendered as a span. The only href is the employer.
    title = '<span class="jname job-name">合成产品运营助理</span>'
    company = '<a class="comp" href="' + employer + '"><span class="cname company-name">合成企业甲</span></a>'
    missing = dict(reason="layout-changed")
    assert read(title + company) == missing, kind
    for wrong in [employer, "/jobs/", "/jobs/search", "/jobs/list?keyword=abc", "/profile/42",
                  "/company/42?jobId=999", "/about?jobId=999", "https://foreign.invalid/job/42"]:
        assert read(f'<a href="{wrong}">{title}</a>' + company) == missing, (kind, wrong)
    assert read(title + f'<a class="comp" href="{detail}"><span class="company-name">合成企业甲</span></a>') == missing
    assert read(title + company + f'<a hidden href="{detail}">职位详情</a>') == missing
    assert read(title + company + '<a href="/job/123">其他岗位</a><a href="/job/456">查看详情</a>') == missing
    separate = read(title + company + f'<a href="{detail}">职位详情</a>')
    assert [item["source"] for item in separate.get("items", [])] == [expected], (kind, separate)
    result = read(company + f'<a href="{detail}">{title}</a>')
    assert [(x["title"], x["company"], x["source"]) for x in result.get("items", [])] == [
        ("合成产品运营助理", "合成企业甲", expected)
    ], (kind, result)


def test(call, page):
    script = (ROOT / "observe.js").read_text("utf-8").replace("export function observe", "function observe")
    reader = "(options) => { " + script + "\nreturn observe(options) }"
    fixture = """<!doctype html><meta charset="utf-8"><title>招聘</title>
    <article class="job-card job-card-wrapper joblist-box__item">
        <a class="job-name job-title jobinfo__name" href="/job_detail/1.html?securityId=private">体验运营岗位</a>
        <p class="company-name companyinfo__name">合成机器人厂</p>
        <p class="salary">底薪8000元</p><p class="job-desc">无需编程，联系 fixture@example.org</p>
    </article><article hidden class="job-card"><a href="/job/2">隐藏岗位</a>
    <span class="company-name">隐藏企业</span></article>"""
    # The context is offline. Every navigation receives literal HTML, no upstream handler.
    page.context.set_offline(True)
    page.route("**/*", lambda r: r.fulfill(status=200,content_type="text/html; charset=utf-8",body=fixture))
    original = call("state")
    for kind, root in SITES.items():
        url = "https://" + root + "/jobs/"
        page.goto(url)
        scope = dict(extensionId="jobdesk.source."+kind, url=url, query="体验运营",city="",page=1,limit=10)
        ticket = call("observation_begin", scope=scope,consent=True)
        assert ticket["v"] == 2
        options = dict(root=root, exact=kind=="enterprise", **ticket)
        out = page.evaluate(reader, options)
        assert len(out.get("items",[]))==1 and "private" not in str(out) and "fixture@" not in str(out), (kind,out)
        reply = {key:ticket[key] for key in ["v","requestId","extensionId","page","url"]}
        reply.update(op="jobs.observed", authoritative=False, **out)
        checked = call("observation_preview", reply=reply)
        assert not checked["imported"] and checked["preview"]==reply
        saved = dict(kind="browser",url=url,name=checked["name"],items=out["items"])
        call("search_capture", **dict(saved,items=[dict(out["items"][0],company="替换")]),reject=True)
        assert call("search_capture",**saved)["added"] == 1
        call("search_capture",**saved,reject=True)
        call("observation_preview",reply=reply,reject=True)
        check_links(page, reader, options, kind, root)
        for html,reason in [("<input type=password>","login-required"),("<h1>安全验证</h1>","verification-required"),
                            ("<h1>访问受限</h1>","blocked")]:
            page.set_content(html+fixture)
            assert page.evaluate(reader,options)==dict(reason=reason)
    assert call("search_results")["total"]==len(SITES)
    assert call("state")["jobs"]==original["jobs"]
    print("PASS 8 synthetic layouts, employer vs job links, 24 stop cases, scope, redaction, altered content and replay protection")


if __name__=="__main__":
    manifest = json.loads((ROOT / "manifest.json").read_text("utf-8"))
    assert set(manifest["permissions"])=={"activeTab","scripting","storage"}
    assert not any(k in manifest for k in ["host_permissions","background","content_scripts"])
    binary=example("qa_bridge","JOBDESK_QA_MCP_DIR","test: blocked external action")
    with tempfile.TemporaryDirectory() as tmp, bridge(binary,Path(tmp).resolve()) as call, sync_playwright() as pw:
        browser=pw.chromium.launch(channel="msedge",headless=True,args=["--disable-background-networking","--disable-extensions"])
        try:
            test(call,browser.new_page(service_workers="block"))
        finally:
            browser.close()
