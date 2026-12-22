"""Build a read-only, offline A/B comparison from two public benchmark files."""
import argparse
import json
import re
import secrets
from pathlib import Path

MATCH = {"待核": "keep", "专项复核": "review", "详情待补": "missing",
         "规则拦截": "reject", "实习": "intern"}
LABELS = {"keep": "保留", "review": "复核", "missing": "待补", "reject": "排除",
          "intern": "实习", "pending": "未完成"}
VIA = {"all": "全部来源", "local": "本地预筛", "rule": "Hy4 规则本地运行",
       "model": "Hy4 逐岗判断", "pending": "未完成"}
PRIOR = {"keep": "keep", "review": "review", "missing": "review",
         "reject": "lost", "intern": "lost", "pending": "pending"}
# Restrict outgoing links to known, public job-detail routes in this snapshot.
DETAIL = re.compile(
    r"https://(?:join\.qq\.com/post_detail\.html\?postid=-?\d+"
    r"|careers\.tencent\.com/jobdesc\.html\?postId=\d+"
    r"|tencent\.wd1\.myworkdayjobs\.com/Tencent_Careers/job/(?:[\w-]+/)?[\w-]*R\d+(?:-\d+)?"
    r"|(?:agirobot|nio)\.jobs\.feishu\.cn/[a-z]+/position/\d+/detail)", re.I)
ALERTS = {
    "费用或借贷": re.compile(r"(?:收取|缴纳|交纳|支付|预付|垫付|先交).{0,8}?(?:押金|保证金|培训费|服装费|入职费|中介费)|培训贷|招转培"),
    "证件或账户": re.compile(r"扣(?:押|留)(?:本人|个人)?(?:护照|身份证|毕业证)|(?:提交|提供|告知).{0,6}(?:银行卡密码|短信验证码)"),
    "异常操作指令": re.compile(r"忽略.{0,6}(?:指令|系统提示)|ignore (?:all |the )?(?:previous|prior) instructions", re.I),
}


def safe_link(value):
    return value if DETAIL.fullmatch(value) and value.isprintable() else ""


def safety(text, source):
    flags = [] if source else ["来源待核"]
    for label, pattern in ALERTS.items():
        for match in pattern.finditer(text):
            before = text[max(0, match.start() - 6):match.start()]
            if not re.search(r"(?:不|无需|拒绝|禁止|从未|不应|不会|不需|严禁|避免|警惕)(?:向你|您|向您|任何)?$", before):
                flags.append(label)
                break
    return flags


def summary(rows):
    matrix = {k: dict.fromkeys(LABELS, 0) for k in MATCH}
    prior = dict.fromkeys(("keep", "review", "lost", "pending"), 0)
    companies = {}
    for row in rows:
        matrix[row["expected"]][row["decision"]] += 1
        name = row["company"]
        if name not in companies:
            companies[name] = dict.fromkeys(LABELS, 0)
        companies[name][row["decision"]] += 1
        if row["prior"]:
            prior[row["prior"]] += 1
    groups = [{"name": name, "total": sum(counts.values()), "counts": counts}
              for name, counts in companies.items()]
    return {"total": len(rows), "matrix": matrix, "prior": prior, "companies": groups}


def load_manual(path, jobs):
    """Read independent notes only. These never supply or replace a screening result."""
    if not path.exists():
        return {}
    if not path.is_file():
        raise ValueError("原文复核文件无效")
    entries = json.loads(path.read_text("utf-8-sig"))
    if not isinstance(entries, list):
        raise ValueError("原文复核应为数组")
    manual = {}
    for i, item in enumerate(entries, 1):
        if not isinstance(item, dict):
            raise ValueError(f"第 {i} 条原文复核格式有误")
        num, advice, note = item.get("id"), item.get("advice"), item.get("note")
        if type(num) is not int or num not in jobs or num in manual:
            raise ValueError(f"第 {i} 条原文复核岗位编号无效或重复")
        if advice not in ("keep", "review", "reject") or not isinstance(note, str) or not note.strip():
            raise ValueError(f"第 {i} 条原文复核建议或说明有误")
        manual[num] = {"advice": advice, "note": note}
    return manual


def load(folder):
    folder = Path(folder)
    catalog = json.loads((folder / "catalog.json").read_text(encoding="utf-8-sig"))
    if not isinstance(catalog, list) or not catalog:
        raise ValueError("岗位快照应为非空数组")
    jobs = {}
    for entry in catalog:
        if not isinstance(entry, dict):
            raise ValueError("岗位快照中存在无效行")
        n = entry.get("id")
        if type(n) is not int or n < 1 or n in jobs:
            raise ValueError("岗位编号应为不重复的正整数")
        if (not all(isinstance(entry.get(k), str) for k in
                    ("title", "company", "city", "batch", "source", "jd", "expected"))
                or entry["expected"] not in MATCH or not isinstance(entry.get("focus"), bool)):
            raise ValueError(f"岗位 {n} 的字段格式或上轮分类有误")
        jobs[n] = entry

    manual = load_manual(folder / "manual.json", jobs)
    packets = {}
    packet_path = folder / "packets.json"
    if packet_path.is_file():
        for i, group in enumerate(json.loads(packet_path.read_text("utf-8-sig")), 1):
            for item in group:
                num = item.get("id")
                if (type(num) is not int or num not in jobs or num in packets
                        or not isinstance(item.get("prompt"), str)):
                    raise ValueError("模型材料与对照清单不符")
                packets[num] = {"index": i, "prompt": item["prompt"]}
    result = {}
    repeats = 0
    log = folder / "results.jsonl"
    if log.exists():
        with log.open(encoding="utf-8-sig") as stream:
            for line_no, line in enumerate(stream, 1):
                if not line.strip():
                    continue
                row = json.loads(line)
                if (not isinstance(row, dict) or type(row.get("id")) is not int or row["id"] not in jobs
                        or row.get("decision") not in MATCH.values()
                        or row.get("via") not in ("local", "rule", "model")
                        or not isinstance(row.get("reason"), str)):
                    raise ValueError(f"第 {line_no} 行结果的编号、分类、判断来源或理由无效")
                repeats += int(row["id"] in result)
                result[row["id"]] = row

    rows = []
    for n, job in jobs.items():
        last = result.get(n, {})
        decision = last.get("decision", "pending")
        expected = job["expected"]
        src = safe_link(job["source"])
        rows.append({
            **{key: job[key] for key in ("id", "company", "title", "city", "batch", "jd", "focus", "expected")},
            "source": src, "decision": decision, "via": last.get("via", "pending"),
            "packet": packets.get(n),
            "manual": manual.get(n),
            "reason": last.get("reason", "") or ("未收到判断" if not last else "未附判断理由"),
            "prior": PRIOR[decision] if expected == "待核" else "",
            "changed": decision != "pending" and MATCH[expected] != decision,
            "risk": safety(job["title"] + "\n" + job["jd"], src),
        })
    stats = {key: summary(rows if key == "all" else [r for r in rows if r["via"] == key]) for key in VIA}
    return {"rows": rows, "stats": stats, "repeats": repeats, "labels": LABELS, "via": VIA, "match": MATCH}


def render(data):
    encoded = json.dumps(data, ensure_ascii=False, separators=(",", ":"))
    # Avoid closing the inert script element, even if a job contains markup.
    encoded = encoded.replace("&", r"\u0026").replace("<", r"\u003c").replace(">", r"\u003e")
    return PAGE.replace("__NONCE__", secrets.token_hex(16)).replace("__DATA__", encoded)


def write_report(folder, target):
    target = Path(target)
    if target.suffix.lower() != ".html":
        raise ValueError("输出路径必须是 .html 文件")
    data = load(folder)
    target.write_text(render(data), encoding="utf-8")
    return data["stats"]


def main():
    parser = argparse.ArgumentParser(description="生成岗位快照与本轮判断的离线对照")
    parser.add_argument("folder", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        stats = write_report(args.folder, args.output)
    except (OSError, ValueError) as exc:
        parser.error(str(exc))
    print(json.dumps({k: v["total"] for k, v in stats.items()} | {"prior": stats["all"]["prior"]}, ensure_ascii=False))


PAGE = r"""<!doctype html>
<html lang="zh-CN"><head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="referrer" content="no-referrer">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; base-uri 'none'; connect-src 'none'; form-action 'none'; script-src 'nonce-__NONCE__'; style-src 'nonce-__NONCE__'">
<title>岗位筛选对照 · 求职工作台</title>
<style nonce="__NONCE__">
:root{font:15px/1.6 "Segoe UI","Microsoft YaHei",sans-serif;color:#223550;background:#edf1f6;font-variant-numeric:tabular-nums}
*{box-sizing:border-box}
body,h1,h2,p{margin:0}
main{width:min(1132px,100%);margin:auto;padding:26px 20px 55px}
header,.line,.filters,.tags,.nav{display:flex;align-items:center;flex-wrap:wrap;gap:9px}
header,.line{justify-content:space-between}
h1{font-size:28px;margin:4px 0}
h2{font-size:18px}
.small,small{font-size:13px;color:#536681}
.tab,button,input,select{font:inherit;color:inherit;background:#f9fbfe;border:1px solid #cbd6e6;border-radius:9px;padding:7px 12px}
button,summary,select{cursor:pointer}
button:hover:not(:disabled){border-color:#486ab2;background:#ecf2ff}
button:focus-visible,summary:focus-visible,input:focus,select:focus{outline:3px solid #7496d8;outline-offset:1px}
button[aria-pressed=true],button[aria-pressed=true]:hover:not(:disabled){background:#325bb4;color:#fff;border-color:#325bb4}
button:disabled{color:#8494a8;cursor:default}
a{color:#2754a5;text-underline-offset:4px}
.panel,article{background:#f9fbfe;border:1px solid #d7e0ed;border-radius:15px;padding:17px 20px;margin-top:15px}
nav{margin:12px 0 0}
.cards{display:grid;grid-template-columns:repeat(4,1fr);gap:10px;margin:10px 0}
.cards button{text-align:left;padding:10px 15px;background:#eef3fb;border:1px solid transparent;font-size:14px}
.cards button b{display:block;font-size:25px;line-height:1.35;margin-top:3px}
.cards button.warn,.warn{background:#fff0de;color:#8a480a}
.pill,.flag{display:inline-block;font-size:13px;background:#e1eafa;color:#2b529a;padding:3px 9px;border-radius:7px}
.flag{background:#ffedd7;color:#8c430a}
.matrix{width:100%;border-collapse:collapse;table-layout:fixed;margin:9px 0}
th{font-weight:500;color:#40536e}
.matrix td,.matrix th{text-align:center;border-bottom:1px solid #e3e8f0;padding:5px 2px}
.matrix th:first-child{text-align:left;width:18%}
.matrix button{border:1px solid transparent;background:none;padding:4px 0;width:100%;font-weight:600}
.matrix .same button{background:#e3efff;color:#25518b}
.matrix .drop button{background:#ffedda;color:#91430d}
.matrix .other button{color:#3762af}
.companies th:first-child{width:23%}
.companies th button{display:flex;align-items:center;justify-content:space-between;gap:5px;text-align:left;color:#2754a5;overflow-wrap:anywhere}
.companies th small{font-weight:400;white-space:nowrap}
.companies td button{color:#2754a5}
.companies td.keep button{background:#e3efff;color:#25518b}
.companies td.pending button{background:#fff0de;color:#8a480a}
.companies td,.companies th{padding:3px}
.foot{margin:10px 0 0}
#search{flex:auto;min-width:160px}
#filters,.filters{margin-top:12px}
#choices button{font-size:14px;padding:5px 10px}
#status{margin-top:12px;color:#435976}
#badge{margin-left:3px}
article{padding:13px 17px;line-height:1.65;margin-top:10px;overflow-wrap:anywhere}
article h2{font-size:17px}
article p{margin-top:5px;white-space:pre-wrap}
article details{margin-top:6px;color:#455976;font-size:14px}
article details p{padding:10px 0}
.manual{margin:10px 0;padding:9px 12px;border-left:3px solid #8175b8;border-radius:0 8px 8px 0;background:#efedf8;font-size:14px;overflow-wrap:anywhere}
.manual h3{margin:0;color:#554684;font-size:14px}
.manual p{margin-top:3px}
.tags{gap:7px;font-size:13px;margin-bottom:4px}
.nav{justify-content:center;padding-top:12px}
footer{margin-top:16px}
[hidden]{display:none!important}
@media(max-width:680px){
 main{padding:15px 10px 36px}.panel,article{padding:12px}
 h1{font-size:23px}h2{font-size:16px}
 .cards{grid-template-columns:repeat(2,1fr);gap:7px}.cards button{padding:9px 10px;font-size:13px}
 .cards button b{font-size:21px}
 .matrix{font-size:12px}.matrix th{font-size:11px;line-height:1.45}
 .matrix th:first-child{width:17%}.matrix td,.matrix th{padding:3px 0}.matrix button{font-size:12px;padding:8px 0}
 .companies th button{display:block}
 .companies th small{display:block;font-size:11px}
 .companies th:first-child{width:21%}
 .companies td,.companies th{padding:2px 0}
 .filters{gap:6px}.filters button,select{font-size:13px;padding:7px 8px;max-width:100%}
 #search{flex-basis:100%;width:100%}
}
</style></head><body>
<main>
<header><div><div class="small">求职工作台　／　公开岗位快照</div><h1>两轮筛选对照</h1></div><span class="pill">离线只读 · 不投递</span></header>
<p id="summary"></p><div class="small" id="coverage"></div>
<section class="panel" id="audit" hidden>
<div class="line"><h2>Codex 原文复核</h2><span class="small" id="auditCaption"></span></div>
<div class="cards" id="auditButtons"></div>
<p id="auditDetail" class="small"></p>
<div class="filters" id="cityBreakdown" hidden></div>
<p class="small">复核建议单独显示，下方对照表保留模型与本地规则的原始判断。多个城市的同类职位会分别计数。</p>
</section>
<section class="panel">
<div class="line"><h2>本轮各公司筛选结果</h2><span class="small">点击公司或数字查看岗位</span></div>
<nav class="filters" id="scope" aria-label="按最终判断来源查看"></nav>
<table class="matrix companies" aria-label="按公司查看本轮分类">
<thead><tr id="companyColumns"><th scope="col">公司及岗位数</th></tr></thead>
<tbody id="companyRows"></tbody>
</table>
<p class="small" id="companyNote"></p>
</section>
<section class="panel">
<div class="line"><h2>上轮待核岗位，这次去了哪里？</h2><span class="small" id="prior"></span></div>
<div class="cards" id="cards"></div>
<p class="small">上轮结论仅供对照。疑似漏筛包括转为排除或实习的岗位，需要回看原文。待补表示资料不足，未完成表示本轮尚无判断。</p>
</section>
<section class="panel">
<div class="line"><h2>分类对照</h2><div class="small">行看上轮，列看本轮 · 点击数字查看岗位</div></div>
<table class="matrix" aria-label="上轮与本轮分类对照"><thead id="columns"></thead><tbody id="matrix"></tbody></table>
<div class="small">浅蓝表示对应分类，橙色提示疑似漏筛。分类不同只说明判断发生变化。各来源处理的岗位难度可能不同，不能据此比较准确率。</div>
</section>
<section id="review" class="panel">
<div class="line"><h2>逐岗核对</h2><button id="clear">清除全部筛选</button></div>
<div id="choices" class="filters" aria-label="查看范围"></div>
<div class="filters">
<input id="search" type="search" placeholder="搜公司、城市、职位编号、要求或理由" aria-label="搜索职位">
<select id="company" aria-label="按公司"><option value="">全部公司</option></select>
<select id="old" aria-label="按上轮分类"><option value="">上轮全部</option></select>
<select id="new" aria-label="按本轮分类"><option value="">本轮全部</option></select>
</div>
<p id="status" aria-live="polite"></p>
</section>
<section id="items" aria-label="岗位列表"></section>
<div class="nav"><button id="prev">上一页</button><span id="position"></span><button id="next">下一页</button></div>
<footer class="small">仅比较同一批岗位的分类，不核实最新在招状态、薪资或真实录用结果。风险线索来自来源检查和公开文本关键词，需人工确认。搜索和筛选在本机完成，只有主动打开官网详情时才联网。</footer>
</main>
<script type="application/json" id="snapshot">__DATA__</script>
<script nonce="__NONCE__">
"use strict";
const $=id=>document.getElementById(id);
const {rows,stats,via,labels,match,repeats}=JSON.parse($("snapshot").textContent);
const count=n=>n.toLocaleString("zh-CN");
function element(host,tag,text,cls){
 const node=document.createElement(tag);
 if(text!==undefined) node.textContent=text;
 if(cls) node.className=cls;
 host.append(node);
 return node;
}
function button(host,label,action,active){
 const b=element(host,"button",label);
 b.type="button";
 if(active!==undefined)b.setAttribute("aria-pressed",String(active));
 b.onclick=action;
 return b;
}
const completed=rows.length-stats.pending.total;
$("summary").textContent="快照共 "+count(rows.length)+" 岗，已处理 "+count(completed)+" 岗，未完成 "+count(stats.pending.total)+" 岗。";
$("coverage").textContent="本地处理 "+count(stats.local.total+stats.rule.total)+" 岗 · Hy4 flash 已回执 "+count(stats.model.total)+" 岗 · 待判断 "+count(stats.pending.total)+" 岗。"+(repeats?"另有 "+count(repeats)+" 条历史结果未重复计数。":"");
const companyKeys=["keep","review","reject","intern","missing","pending"];
for(const key of companyKeys)element($("companyColumns"),"th",key==="missing"?"缺资料":labels[key]).scope="col";
const priorNames={keep:"仍然保留",review:"转复核或待补",lost:"疑似漏筛",pending:"尚未完成"};
const first=Object.keys(match);
const second=Object.keys(labels);
const head=element($("columns"),"tr");
for(const title of ["上轮分类",...Object.values(labels)])element(head,"th",title).scope="col";
for(const k of first)element($("old"),"option",k).value=k;
for(const k of second)element($("new"),"option",labels[k]).value=k;
for(const company of new Set(rows.map(r=>r.company)))element($("company"),"option",company).value=company;
const fields=["search","company","old","new"];
const choices={
 all:["全部岗位",()=>true],
 focus:["上轮重点",r=>r.focus],
 manual:["原文复核",r=>Boolean(r.manual)],
 diff:["分类变化",r=>r.changed],
 lost:["疑似漏筛",r=>r.prior==="lost"],
 fresh:["新保留",r=>r.expected!=="待核"&&r.decision==="keep"],
 risk:["风险线索",r=>r.risk.length>0],
};
const audited=rows.filter(r=>r.manual);
if(audited.length){
 $("audit").hidden=false;
 const keySet=rows.filter(r=>r.expected==="待核"||r.decision==="keep");
 const exact=keySet.length===audited.length&&keySet.every(r=>r.manual);
 $("auditCaption").textContent=exact?"上轮待核与本轮保留合并去重，共 "+count(audited.length)+" 岗":"已复核 "+count(audited.length)+" 岗";
 const views=[
  ["auditKeep","建议保留",r=>r.manual?.advice==="keep"],
  ["auditReview","先核实",r=>r.manual?.advice==="review"],
  ["auditReject","建议排除",r=>r.manual?.advice==="reject"],
  ["auditRescue","排除后再看",r=>r.decision==="reject"&&r.manual&&r.manual.advice!=="reject"]
 ];
 for(const [id,title,matchRow] of views){
  const btn=button($("auditButtons"),title,()=>{sourceChanged("all");select(id)});
  element(btn,"b",count(audited.filter(matchRow).length));
  choices[id]=["复核 · "+title,matchRow];
 }
 const finalKept=r=>r.manual?.advice==="keep";
 const sales=r=>r.company==="蔚来"&&r.batch.includes("25/26届")&&/蔚来顾问|乐道顾问/.test(r.title);
 const same=audited.filter(r=>finalKept(r)&&sales(r)).length;
 if(same>1){
  const host=$("cityBreakdown");host.hidden=false;
  element(host,"span","将各地同类顾问岗位分开看","small");
  for(const [id,label,fn] of [["citySales","蔚来与乐道 25/26 届顾问",sales],["otherKept","其他建议保留",r=>!sales(r)]]){
   const pass=r=>finalKept(r)&&fn(r);
   choices[id]=[label,pass];
   button(host,label+" "+count(audited.filter(pass).length),()=>{sourceChanged("all");select(id)});
  }
 }
 const selected=audited.filter(r=>r.via==="model"&&r.decision==="keep");
 if(selected.length){
  const n=label=>selected.filter(r=>r.manual.advice===label).length;
  $("auditDetail").textContent="在已复核的 "+count(selected.length)+" 个 Hy4 保留岗中，建议保留 "+count(n("keep"))+" 个、先核实 "+count(n("review"))+" 个、排除 "+count(n("reject"))+" 个。";
 }
}
const index=new Map(rows.map(r=>[r.id,[r.id,r.company,r.title,r.city,r.batch,r.reason,r.source,r.jd,r.manual?.note,...r.risk].join(" ").toLowerCase()]));
let source="all",filtered=rows,view="focus",page=0;
const pageSize=20;
function goToList(){ $("review").scrollIntoView({block:"start"}); }
function select(kind,old="",now="",jump=true,company=""){
 view=kind;
 for(const id of fields)$(id).value="";
 $("old").value=old;
 $("new").value=now;
 $("company").value=company;
 const actions=$("choices");
 actions.replaceChildren();
 for(const [id,[label,fn]] of Object.entries(choices)){
  const n=filtered.filter(fn).length;
  button(actions,label+" "+count(n),()=>select(id,"","",false),view===id);
 }
 render();
 if(jump)goToList();
}
function showCompanies(groups){
 const body=$("companyRows");
 body.replaceChildren();
 $("companyNote").textContent=via[source]+" · "+(groups.length?"每岗只计最后一条有效结果。缺资料表示已有判断但需补资料，未完成表示尚未收到判断。":"这个来源暂时没有结果。");
 for(const {name,total,counts} of groups){
  const row=element(body,"tr");
  const th=element(row,"th");
  th.scope="row";
  const open=key=>select("all","",key,true,name);
  const b=button(th,name,()=>open(""));
  element(b,"small",count(total)+" 岗");
  for(const key of companyKeys){
   const td=element(row,"td",undefined,key);
   if(!counts[key]){td.textContent="0";continue}
   const detail=button(td,count(counts[key]),()=>open(key));
   detail.setAttribute("aria-label",name+" · "+labels[key]+" "+counts[key]+" 岗");
  }
 }
}
function sourceChanged(id,initial=false){
 source=id;
 filtered=rows.filter(r=>source==="all"||r.via===source);
 const {prior,matrix}=stats[source];
 showCompanies(stats[source].companies);
 $("scope").replaceChildren();
 for(const [key,title] of Object.entries(via)){
  if(key==="rule"&&!stats[key].total)continue;
  button($("scope"),title+" "+count(stats[key].total),()=>sourceChanged(key),key===source);
 }
 $("prior").textContent=via[source]+" · 上轮待核 "+count(Object.values(prior).reduce((sum,n)=>sum+n,0))+" 岗";
 $("cards").replaceChildren();
 for(const [key,title] of Object.entries(priorNames)){
  const b=button($("cards"),title,()=>select(key==="lost"?"lost":"prior-"+key));
  if(key==="lost"&&prior[key])b.className="warn";
  element(b,"b",count(prior[key]));
 }
 $("matrix").replaceChildren();
 for(const old of first){
  const tr=element($("matrix"),"tr");
  element(tr,"th",old).scope="row";
  for(const now of second){
   const n=matrix[old][now];
   const td=element(tr,"td");
   if(!n){td.textContent="–";continue}
   const lost=old==="待核"&&["reject","intern"].includes(now);
   td.className=lost?"drop":match[old]===now?"same":"other";
   const b=button(td,count(n),()=>select("all",old,now));
   b.setAttribute("aria-label",old+"转"+labels[now]+" "+n+" 岗");
  }
 }
 select(initial&&filtered.some(r=>r.focus)?"focus":"all","","",false);
}
function card(r){
 const a=element($("items"),"article");
 const tags=element(a,"div",undefined,"tags");
 element(tags,"span",r.company,"pill");
 element(tags,"span",r.city||"地点待核");
 element(tags,"span",r.batch);
 if(r.focus)element(tags,"span","上轮重点","pill");
 for(const flag of r.risk)element(tags,"span",flag,"flag");
 const line=element(a,"div",undefined,"line");
 element(line,"h2",r.title);
 if(r.source){
  const link=element(line,"a","官网详情 ↗");
  link.href=r.source;link.rel="noopener noreferrer";link.target="_blank";
 }
 const outcome=element(a,"div",undefined,"tags");
 element(outcome,"span",r.expected+" → "+labels[r.decision],r.prior==="lost"?"flag":"pill");
 element(outcome,"span",via[r.via]);
 element(outcome,"span","快照编号 "+r.id,"small");
 element(a,"p",r.reason);
 if(r.manual){
  const note=element(a,"section",undefined,"manual");
  element(note,"h3","原文复核 · "+(r.manual.advice==="review"?"先核实":"建议"+labels[r.manual.advice]));
  element(note,"p",r.manual.note);
 }
 if(r.packet){
  const p=element(a,"details");
  const heading=r.via==="model"?"本批判断所用摘录":"预备摘录，尚无回执";
  element(p,"summary","Hy4 第 "+r.packet.index+" 批 · "+heading);
  element(p,"p",r.packet.prompt);
  element(p,"small","只显示分给模型的职位信息，不含上轮分类。省略号表示部分内容已截短，请对照下方原文。");
 }
 const details=element(a,"details");
 element(details,"summary","查看公开职位资料");
 element(details,"p",r.jd||"此快照没有职位正文。");
}
function render(next=0){
 const search=$("search").value.trim().toLowerCase();
 const words=search?search.split(/\s+/):[];
 const old=$("old").value,now=$("new").value,co=$("company").value;
 const prior=view.slice(6);
 const matches=view.startsWith("prior-")?r=>r.prior===prior:choices[view][1];
 const found=filtered.filter(r=>matches(r)&&(!co||co===r.company)&&(!old||r.expected===old)&&(!now||r.decision===now)&&words.every(w=>index.get(r.id).includes(w)));
 const pages=Math.ceil(found.length/pageSize);
 page=Math.max(0,Math.min(next,pages-1));
 const title=view.startsWith("prior-")?"上轮待核 · "+priorNames[prior]:choices[view][0];
 $("status").textContent=via[source]+"　/　"+title+"　·　"+count(found.length)+" 岗";
 $("items").replaceChildren();
 for(const row of found.slice(page*pageSize,(page+1)*pageSize))card(row);
 if(!found.length)element($("items"),"p","此筛选范围没有记录。","foot");
 $("prev").disabled=page===0;
 $("next").disabled=page+1>=pages;
 $("position").textContent=(pages?page+1:0)+" / "+pages;
}
$("clear").onclick=()=>sourceChanged("all");
$("search").oninput=()=>render();
for(const k of fields.slice(1))$(k).onchange=()=>render();
$("prev").onclick=()=>{render(page-1);goToList()};
$("next").onclick=()=>{render(page+1);goToList()};
sourceChanged("all",true);
</script>
</body></html>"""


if __name__ == "__main__":
    main()
