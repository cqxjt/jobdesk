"""Build offline, score-free search fixtures. This module never imports product logic."""
from collections import Counter, defaultdict
from datetime import date, datetime
from hashlib import sha256
import json
from pathlib import Path
import re
import unicodedata
from urllib.parse import parse_qsl, urlencode, urlsplit, urlunsplit

FOCUS = (2979, 3223, 3420, 3481, 3835, 5347)
CASES = Path(__file__).with_name("search_upgrade_qa_cases.json")
PUBLIC = ("company", "title", "jd", "city", "batch", "pay", "source_date", "deadline")


def check(ok, message):
    if not ok:
        raise ValueError(message)


def read(file):
    return json.loads(Path(file).read_text(encoding="utf-8-sig"))


def write(file, value):
    with Path(file).open("x", encoding="utf-8") as f:
        json.dump(value, f, ensure_ascii=False, indent=2, allow_nan=False)
        f.write("\n")


def digest(value):
    return sha256(value.encode("utf-8")).hexdigest()


def sha(file):
    return sha256(Path(file).read_bytes()).hexdigest()


def now():
    return datetime.now().astimezone().isoformat(timespec="seconds")


def normalized(value):
    return re.sub(r"[\W_]+", "", unicodedata.normalize("NFKC", value).casefold())


def duty_key(jd):
    # Report exact text groups separately from human adjudication of job identity.
    return digest(re.sub(r"\s+", "", jd))


def clean(text):
    return re.sub(r"https?://[^\s，；。]+|[\w.+-]+@[\w.-]+|(?<!\d)(?:1[3-9]\d{9}|\d{15,18}[Xx]?)(?!\d)",
                  "[略]", text, flags=re.I).replace("@", "＠").strip()


def link(raw):
    u = urlsplit(raw)
    check(u.scheme == "https" and u.hostname and "." in u.hostname and not u.username
          and not u.password and not u.port and not re.search(r"[\s\\]", raw),
          "Expected a public HTTPS source without credentials")
    fields = []
    for k, v in parse_qsl(u.query, keep_blank_values=True):
        if k.casefold().startswith("utm_") or k.lower() in ("fbclid", "gclid", "msclkid"):
            continue
        check(not re.search(r"auth|session|token|password|secret|cookie|securityid|ticket|api.?key|^sid$", k, re.I),
              "Source contains restricted URL parameters")
        fields.append((k, v))
    return urlunsplit(("https", u.hostname, u.path.rstrip("/"), urlencode(sorted(fields)), u.fragment))


def index(rows, key="id"):
    by_id = {r[key]: r for r in rows}
    check(len(by_id) == len(rows), f"Duplicate {key} in input")
    return by_id


def historical_html(file):
    # Parse the embedded JSON, never load the page or run JavaScript.
    _, sep, tail = file.read_text(encoding="utf-8-sig").partition("const dataset=")
    check(sep, "Missing historical dataset")
    rows, _ = json.JSONDecoder().raw_decode(tail.lstrip())
    return index(rows)


def evidence(uid, r):
    obj = {k: clean(r.get(k) or "") for k in PUBLIC}
    check(all(obj[k] for k in ("company", "title", "jd")), f"Missing required text for {uid}")
    return dict(id=uid, source=link(r["source"]), duty=duty_key(obj["jd"]), **obj)


def history(args):
    human = index(read(args.archive / "manual.json"))
    archive = index(read(args.archive / "catalog.json"))
    old = historical_html(args.history)
    other = historical_html(args.comparison)
    check(len(old) == 126 and old.keys() == other.keys() and set(FOCUS) <= old.keys(),
          "Expected the same historical 126 IDs and all six disputes")
    fixed, labels = [], {}
    for i in sorted(old):
        a, b, c, h = old[i], other[i], archive[i], human[i]
        for field in ("company", "title", "city", "jd", "cohort"):
            check(a[field] == b[field] == c["batch" if field == "cohort" else field],
                  f"Historical text mismatch at {i}/{field}")
        check(a["target"] == b["ref"] == h["advice"] and h["advice"] in ("keep","review","reject")
              and a["note"] == h["note"] and h["note"].strip(), f"Reference mismatch at {i}")
        key = f"F{i}"
        fixed.append(evidence(key, c))
        labels[key] = dict(reference=h["advice"], note=clean(h["note"]), disputed=i in FOCUS,
                           provenance=f"manual.json#{i}", status="historical_reference")
    return fixed, labels, archive, human


def exposure_sets(records):
    return {field: sorted(set(values)) for field, values in (
        ("employers", [digest(normalized(r["company"]).removesuffix("校招")) for r in records]),
        ("tenants", [digest(urlsplit(link(r["source"])).hostname) for r in records]),
        ("templates", [digest(normalized(r["jd"])) for r in records if r["jd"].strip()]),
        ("urls", [digest(link(r["source"])) for r in records]),
        ("days", [r["day"] for r in records if r.get("day")]),
    )}


def prepare(args):
    out = args.out
    fixed, labels, archive, manual = history(args)
    extra = sorted(set(manual) - {int(k[1:]) for k in labels})
    archived_day = date.fromisoformat(args.history_day).isoformat()
    trained = [dict(company=r["company"], source=r["source"], jd=r["jd"], day=archived_day)
               for r in archive.values()]
    # Count overlapping public snapshots by stable posting links, not by row totals.
    seen = read(args.exposed)
    seen_urls = {link(r["source"]) for r in seen}
    known = {normalized(r["company"]) for r in seen + fixed}
    pool = read(args.pool)
    jobs = []
    for i, (url, r) in enumerate(sorted(pool["items"].items()), 1):
        item = evidence(f"P{i:04}", dict(r, source=url, company=r["name"]))
        item["day"] = date.fromisoformat(r["first"][:10]).isoformat()
        jobs.append(item)
    remaining = [r for r in jobs if r["source"] not in seen_urls]
    # A campus label is not a distinct employer for leakage control.
    fresh_names = [r for r in remaining if normalized(r["company"]).removesuffix("校招") not in known]
    control = read(CASES)
    index(control)
    challenges = [evidence(c["id"], dict(c, company="示例企业", source="https://fixture.invalid/"+c["id"]))
                  for c in control]
    groups = defaultdict(list)
    for r in fixed:
        groups[r["duty"]].append(r["id"])
    cases = [r for r in fixed if "顾问" in r["title"]]
    archive_files = [args.history, args.comparison, args.archive/"manual.json",
                     args.archive/"catalog.json", args.pool, args.exposed, CASES]
    report = dict(at=now(), sourceHashes={p.name: sha(p) for p in archive_files},
                  historyDay=archived_day, archiveCount=len(archive), manualCount=len(manual),
                  outsideFixed=extra, historicalReferences=dict(Counter(v["reference"] for v in labels.values())),
                  disputes=[f"F{i}" for i in FOCUS], fixed=len(fixed), companies=len({r["company"] for r in fixed}),
                  dutyGroups=len(groups), repeatedDutyGroups=[v for v in groups.values() if len(v)>1],
                  consultants=len(cases), consultantGroups=len({r["duty"] for r in cases}),
                  challengeCount=len(challenges), exposed=len(seen), exposedURLs=len(seen_urls),
                  poolDate=pool["stamp"], pool=len(jobs), poolURLs=len({r["source"] for r in jobs}),
                  poolDuties=len({r["duty"] for r in jobs}),
                  overlap=len(jobs)-len(remaining), afterURLs=len(remaining),
                  afterCompanyCheck=len(fresh_names), blindEligible=0,
                  note="Previously used archives. No independently annotated, date-isolated holdout.")
    out.mkdir(parents=True, exist_ok=False)
    write(out/"reference.json", labels)
    write(out/"difficult.json", {
        "historicalReject": [k for k, v in labels.items() if v["reference"] == "reject"],
        "historicalReview": [k for k, v in labels.items() if v["reference"] == "review"],
        "syntheticOnly": {r["id"]: r["category"] for r in control},
        "notice": "Synthetic inputs are unlabelled probes, not gold or blind examples."
    })
    write(out/"fixed.json", fixed)
    write(out/"challenge.json", challenges)
    write(out/"archive.json", jobs)
    write(out/"exposure.json", exposure_sets(trained + seen + jobs + challenges))
    report["artifacts"] = {p.name: sha(p) for p in sorted(out.glob("*.json"))}
    write(out/"manifest.json", report)
    print(json.dumps({k:v for k,v in report.items() if k not in ("sourceHashes","artifacts","repeatedDutyGroups")},
                     ensure_ascii=False))


def checked_read(folder, name):
    manifest = read(folder/"manifest.json")
    check(sha(folder/name) == manifest["artifacts"][name], f"Frozen file changed: {name}")
    return read(folder/name)


def draw(rows, size, seed):
    """Systematic sample after stratification; randomize inside each block only."""
    check(size >= 200, "The independent target cannot be reduced below 200")
    check(len({r["id"] for r in rows}) == len(rows), "Ambiguous source IDs")
    def key(r):
        return (r["channel"], r["companyId"], r["day"], r["batch"],
                (r.get("source_date") or "unknown")[:7],
                digest(seed+"|"+r["id"]))
    ordered = sorted(rows, key=key)
    n = min(len(rows), size)
    offset = int(digest(seed+"|start"), 16) % max(len(rows), 1)
    return [ordered[(i*len(rows)+offset)//n] for i in range(n)]


def shingles(text):
    s = normalized(text)
    return {s[i:i+6] for i in range(len(s)-5)}


def partition(rows, exposed):
    """Exclude known calibration leakage; count near duplicates separately."""
    known = {k: set(values) for k, values in exposed.items()}
    accepted, rejected = [], []
    urls, templates, retained = set(), set(), []
    for r in rows:
        employer = digest(normalized(r["company"]).removesuffix("校招"))
        template = digest(normalized(r["jd"]))
        url = link(r["source"])
        host = digest(urlsplit(url).hostname)
        flags = []
        pieces = shingles(r["jd"])
        match = None
        for matched, key in (
            (digest(url) in known["urls"], "seen_url"),
            (employer in known["employers"], "seen_employer"),
            (host in known["tenants"], "seen_tenant"),
            (template in known["templates"], "seen_template"),
            (not r.get("day") or r["day"] in known["days"], "unknown_or_seen_capture_day"),
            (not normalized(r["jd"]), "missing_text"),
            (url in urls, "duplicate_url"), (template in templates, "same_template")
        ):
            if matched:
                flags.append(key)
        if pieces and not flags:
            for uid, prior in retained:
                if .9*len(prior) <= len(pieces) <= len(prior)/.9:
                    similarity = len(pieces & prior) / len(pieces | prior)
                    if similarity >= .90:
                        flags.append("near_template")
                        match = dict(id=uid, jaccard=round(similarity, 6))
                        break
        if flags:
            rejected.append(dict(id=r["id"], reasons=flags, near=match))
        else:
            accepted.append(r)
            urls.add(url)
            templates.add(template)
            retained.append((r["id"], pieces))
    return accepted, rejected


def snapshot(source, prefix):
    snap = read(source/"summary.json")
    check(sha(source/"rows.json") == snap["rowsSHA256"], "Snapshot changed")
    rows = []
    for raw in read(source/"rows.json"):
        row = evidence(prefix+raw["id"],raw)
        # Explicit input allowlist. No scores, historical labels or predictor flags.
        row.update({k: raw[k] for k in ("channel","companyId","day","slot","tier")})
        row["sourceVersion"] = snap["rowsSHA256"]
        rows.append(row)
    index(rows)
    return rows, snap["rowsSHA256"]


def cohort(args):
    """Freeze a separately collected, already known diagnostic cohort."""
    rows, checksum = snapshot(args.snapshot, "")
    check(rows, "No jobs in the snapshot")
    args.out.mkdir(parents=True,exist_ok=False)
    write(args.out/"cohort.json", rows)
    write(args.out/"manifest.json", dict(at=now(),snapshot=checksum,rows=len(rows),
          artifacts={"cohort.json":sha(args.out/"cohort.json")}, blindEligible=False))


def sample(args):
    rows, hashes = [], []
    for i, source in enumerate(args.snapshots, 1):
        data, checksum = snapshot(source, f"{i}-")
        hashes.append(checksum)
        rows.extend(data)
    eligible, excluded = partition(rows, checked_read(args.frozen,"exposure.json"))
    chosen = draw(eligible, args.size, args.seed)
    blind = [dict(r,id=digest(args.seed+"|"+r["source"])[:24]) for r in chosen]
    index(blind)
    summary = dict(at=now(),seed=args.seed,requested=args.size,hashes=hashes,raw=len(rows),
                   deduplicatedLinks=len({r["source"] for r in rows}),
                   rejectedByReason=dict(Counter(f for r in excluded for f in r["reasons"])),
                   eligible=len(eligible),sampled=len(blind),shortfall=max(0,args.size-len(blind)),
                   exposureSHA256=sha(args.frozen/"exposure.json"),
                   channels=dict(Counter(r["channel"] for r in blind)),
                   outletCount=len({r["companyId"] for r in blind}),
                   months=dict(sorted(Counter((r["source_date"] or "unknown")[:7] for r in blind).items())),
                   days=dict(Counter(r["day"] for r in blind)),
                   batches=dict(Counter(r["batch"] or "unknown" for r in blind)),
                   verdict="unverified", manualLabels=0)
    out = args.out
    out.mkdir(parents=True,exist_ok=False)
    write(out/"blind.json",blind)
    write(out/"held_out_of_blind.json",excluded)
    write(out/"annotation_template.json", [
        dict(id=r["id"],reviewer="",evidence="",reviewedAt="",resolution="pending",
             qualification=None,intent=None,active=None,entry=None,salary=None,
             published=None,deadline=None,disagreement="") for r in blind])
    summary["artifacts"] = {p.name:sha(p) for p in sorted(out.glob("*.json"))}
    write(out/"manifest.json",summary)
    print(json.dumps(summary, ensure_ascii=False))
