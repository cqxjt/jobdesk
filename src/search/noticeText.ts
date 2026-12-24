// Local recognition only. No page loads, spreadsheet evaluation or HTML rendering.
export const textLimit = 500_000
export type NoticeRow = {
  company: string
  title: string
  city: string
  jd: string
  deadline: string
  source: string
}
export const emptyRow: NoticeRow = { company: '', title: '', city: '', jd: '', deadline: '', source: '' }

export function publicPage(raw: string) {
  const input = raw.trim()
  if (!/^https:\/\//i.test(input) || input.length > 2500 || /[#\s\\"]/.test(input)) return ''
  try {
    const url = new URL(input)
    if (
      url.username ||
      url.password ||
      url.port ||
      !url.hostname.includes('.') ||
      /(?:\.local|\.internal|\.localhost|\.\d+)\.?$/i.test(url.hostname) ||
      /\.(?:docx?|xlsx?|pdf|zip|rar|csv|png|jpe?g)$/i.test(url.pathname) ||
      /(?:token|password|api_key|sessionid)=/i.test(input)
    )
      return ''
    for (const key of url.searchParams.keys()) {
      if (
        /^(?:token|session|auth|password|access_token|id_token|api_key|authorization|ticket|secret|sid)$/i.test(
          key,
        )
      )
        return ''
    }
    return url.href
  } catch {
    return ''
  }
}

function firstPage(text: string) {
  for (const match of text.matchAll(/https:\/\/[^\s<>"'，。；、）】]+/gi)) {
    const link = publicPage(match[0].replace(/[.,;:)]+$/, ''))
    if (link) return link
  }
  return ''
}

const datePattern =
  /((?:19|20)\d{2})\s*[-./年]\s*(\d{1,2})\s*[-./月]\s*(\d{1,2})日?(?:[T\s]*(\d{1,2})[:：时](\d{1,2})(?:[:：分](\d{1,2}))?分?秒?)?/
const pad = (n: number) => String(n).padStart(2, '0')

export function asDeadline(input: string): string {
  const s = input.trim()
  if (!s) return ''
  if (/^\d{5}(?:\.\d+)?$/.test(s) && +s > 35000 && +s < 80000) {
    // Standard Excel date system, only in a labelled deadline column.
    const d = new Date(Date.UTC(1899, 11, 30) + Math.round(+s * 86400) * 1000)
    return (
      d.toISOString().slice(0, 10) + ' ' + (Number.isInteger(+s) ? '23:59:59' : d.toISOString().slice(11, 19))
    )
  }
  const m = s.match(datePattern)
  if (!m || m[0] !== s) return ''
  const [y, month, day] = [+m[1], +m[2], +m[3]]
  const [h, min, sec] = m[4] ? [+m[4], +m[5], Number(m[6] || 0)] : [23, 59, 59]
  const d = new Date(Date.UTC(y, month - 1, day))
  if (
    d.getUTCFullYear() !== y ||
    d.getUTCMonth() !== month - 1 ||
    d.getUTCDate() !== day ||
    h > 23 ||
    min > 59 ||
    sec > 59
  )
    return ''
  return y + '-' + pad(month) + '-' + pad(day) + ' ' + pad(h) + ':' + pad(min) + ':' + pad(sec)
}

function deadlineIn(text: string) {
  const sections = text.matchAll(/(?:截止(?:时间|日期|至)?|报名时间|报名期限|投递时间|报名日期)[：:\s]*([^\n，；。]{1,100})/g)
  for (const section of sections) {
    const dates = section[1].match(new RegExp(datePattern.source, 'g'))
    if (dates?.length) return asDeadline(dates[dates.length - 1])
  }
  return ''
}

function labeled(text: string, label: RegExp) {
  return text.match(label)?.[1]?.trim() || ''
}
function companyIn(text: string) {
  return (
    labeled(
      text,
      /(?:招聘单位|用人单位|招聘企业|公司名称|企业名称|招聘公司|单位名称|单位|公司|企业)\s*[:：]\s*([^\n\t，,；;。]{1,120}?)(?=\s+(?:工作|岗位|职位|地点|城市|招聘)|[\n\t，,；;。]|$)/,
    ) ||
    labeled(text, /^(?:关于)?([^\s，,。\n\t]{2,55}?(?:大学|学院|公司|集团|研究院)(?:[^\s，,。\n\t]{1,24}?(?:学院|管理处|研究所|办公室|实验室|中心)))(?=聘用|临时用工|公开招聘|招聘)/m) ||
    labeled(
      text,
      /^(?:关于)?([^，,。\n\t]{2,60}?(?:集团|公司|大学|学院|研究院|研究所|中心|医院|银行))(?=\s*(?:20\d\d|招聘|公开招聘|校园招聘|面向|春季|秋季))/m,
    )
  )
}
const cityIn = (s: string) =>
  labeled(s, /(?:工作地点|工作城市|工作地|城市|地点|工作区域)\s*[:：]\s*([^\n，,；;。\t ]{1,60})/)

type Column = keyof NoticeRow | 'omit' | ''
function column(label: string): Column {
  if (label.length > 96) return ''
  const h = label.replace(/\s+|[（(][^）)]*[）)]|[*：:]/g, '').toLowerCase()
  if (
    /^(?:公司|企业|单位|用人单位|工作单位|招聘单位|招聘企业|招聘公司|需求单位|用人部门|招聘部门|所属公司|招录单位|院系|学院|部门|单位全称|company|employer)(?:名称|全称)?$/.test(
      h,
    )
  )
    return 'company'
  if (
    /^(?:招聘岗位|岗位|职位|岗位方向|招聘职位|需求岗位|招聘岗|工种|招录职位|招录岗位|专业技术岗位|title|position|job)(?:名称)?$/.test(
      h,
    )
  )
    return 'title'
  if (/^(?:城市|工作城市|地区|所在地|所在城市|工作地点|工作地|地点|工作区域|city|location)$/.test(h))
    return 'city'
  if (/截止|截至|deadline|报名时间|报名期限|投递时间/.test(h)) return 'deadline'
  if (
    /^(?:公告|来源|原文|官方|官网|详情|岗位|公告原文|招聘公告|官方公告|公开网页|公告网页|公开公告)?(?:网址|链接|地址|url)$|^(?:source|官网)$/.test(
      h,
    )
  )
    return 'source'
  if (/序号|联系人|联系电话|电话|邮箱|二维码|微信|手机号|联系方式|报名方式/.test(h)) return 'omit'
  if (/^(?:jd|职位描述|岗位描述|招聘要求|岗位要求|任职要求|岗位职责|要求|职责|原文|description)$/.test(h))
    return 'jd'
  return ''
}

// Preserve comma/quote escapes, empty columns and newlines inside quoted CSV cells.
function records(text: string, sep: string) {
  const out: string[][] = []
  let row: string[] = [],
    value = '',
    quoted = false
  for (let i = 0; i <= text.length; i++) {
    const c = text[i] ?? '\n'
    if (quoted) {
      if (c !== '"') value += c
      else if (text[i + 1] === '"') {
        value += '"'
        i++
      } else quoted = false
    } else if (c === '"' && !value && sep !== '\t') {
      quoted = true
    } else if (c === sep || c === '\n') {
      row.push(value.trim())
      value = ''
      if (row.length > 160 || out.length > 10_000) throw '表格过宽或行数过多，请拆分后再识别。'
      if (c === '\n') {
        out.push(row)
        row = []
      }
    } else value += c
  }
  if (quoted) throw 'CSV 引号没有闭合，请检查后再导入。'
  return out
}

function table(text: string, csv: boolean) {
  const lines = text.split('\n')
  let sep = ''
  for (const line of lines.slice(0, 60)) {
    if (line.length > 12_000) continue
    for (const delimiter of ['\t', ',', ';', '|', '，', '；']) {
      if (!line.includes(delimiter)) continue
      const headings = line.split(delimiter).map((x) => column(x.replace(/^"|"$/g, '')))
      if (headings.includes('title') && headings.length > 1) {
        sep = delimiter
        break
      }
    }
    if (sep) break
  }
  if (!sep && /\S[ \u3000]{2,}\S/.test(text)) {
    const aligned = text.replace(/[ \u3000]{2,}/g, '\t')
    if (
      aligned
        .split('\n')
        .some((line) => line.includes('\t') && line.split('\t').some((x) => column(x) === 'title'))
    ) {
      text = aligned
      sep = '\t'
    }
  }
  if (!sep && csv) sep = text.includes('\t') ? '\t' : ','
  if (!sep && lines.some((l) => l.split('\t').filter(Boolean).length >= 3)) sep = '\t'
  if (!sep) return []
  const grid = records(text, sep)
  const rows: NoticeRow[] = []
  let head: string[] = [],
    fields: Column[] = []
  const header = grid.findIndex((row) => row.length > 1 && row.some((c) => column(c) === 'title'))
  // A headerless stream of ragged PDF fragments must never be treated as positional CSV.
  if (header < 0) {
    const data = grid.filter(row => row.some(Boolean))
    if (!csv || data.some(r => r.length !== data[0].length || r.length < 3 || r.length > 6)) return []
  }
  let previousCompany = ''
  for (const cells of grid.slice(Math.max(0, header))) {
    if (!cells.some(Boolean)) {
      previousCompany = ''
      continue
    }
    if (cells.length > 1 && cells.some((c) => column(c) === 'title')) {
      head = cells.map((c) => c.slice(0, 64))
      fields = head.map(column)
      previousCompany = ''
      continue
    }
    if (header < 0) {
      if (cells.length < 3) continue
      const [company, title, jd, city = '', ...tail] = cells
      const source = tail.find((x) => /^https?:/i.test(x)) || ''
      const date = tail.find((x) => asDeadline(x)) || ''
      rows.push({ company, title, jd, city, source, deadline: asDeadline(date) })
      continue
    }
    if (cells.length < 2 || cells.every((c) => /^[: \-]*$/.test(c))) continue
    const row = { ...emptyRow }
    const body: string[] = []
    for (let i = 0; i < cells.length; i++) {
      const value = cells[i],
        field = fields[i]
      if (!value || field === 'omit') continue
      if (field === 'deadline') {
        row.deadline = asDeadline(value) || deadlineIn('报名时间：' + value) || value
      } else if (field && field !== 'jd') {
        if (!row[field]) row[field] = value
      } else {
        body.push(
          (head[i] && (field !== 'jd' || fields.filter((k) => k === 'jd').length > 1) ? head[i] + '：' : '') +
            value,
        )
      }
    }
    if (row.company) previousCompany = row.company
    // Secondary headers, trailing notes and totals do not represent vacancies.
    if (!row.title || /^(合计|小计|总计|说明|备注|岗位名称|职位名称)$/.test(row.title)) continue
    row.company ||= previousCompany
    row.jd = body.join('\n')
    rows.push(row)
  }
  return rows
}

const titlePattern =
  /(?:招聘岗位|招聘职位|岗位名称|职位名称|应聘岗位|职位|岗位|招聘职务)[ \t]*[：:][ \t]*([^\n，,；;。\t]{1,160}?)(?=[ \t]+(?:工作|城市|任职|岗位|招聘|地点|人数|要求|职责|截止)|[\n，,；;。\t]|$)/g
function prose(text: string) {
  let titles = [...text.matchAll(titlePattern)]
  if (!titles.length) {
    titles = [...text.matchAll(/招聘岗位(?:及人数|及数量)?[：:]?[ \t]*\n[ \t]*([^\n，,；;。]{1,80})[，, \t]+\d+人/g)]
  }
  if (!titles.length) {
    titles = [
      ...text.matchAll(
        /^[ \t]*(?:[（(][一二三四五六七八九十\d]+[）)]|\d+[、.．]|[一二三四五六七八九十]+、)[ \t]*([^\n，。；：:]{1,45}(?:岗|工程师|经理|助理|专员|人员|技术员|教师|研究员|顾问|主管|运营|设计师|会计|销售|管理|实习生))(?:[ \t]*[（(]?\d+人[）)]?)?[ \t]*$/gm,
      ),
    ]
  }
  if (titles.length > 1000) throw '识别到超过 1000 个岗位，请分段处理。'
  if (!titles.length) return [{ ...emptyRow, jd: text.trim() }]
  // An employer label immediately above a title starts that vacancy, not the previous one.
  const starts = titles.map((match) => {
    const before = text.slice(Math.max(0, match.index! - 180), match.index!)
    const employer = before.match(
      /(?:^|\n)[ \t]*(?:招聘单位|用人单位|公司名称|企业名称|单位名称|单位|公司|企业)[：:][^\n]{1,120}\n[ \t]*$/,
    )
    return employer ? match.index! - employer[0].length : match.index!
  })
  return titles.flatMap((match, i) => {
    const end = starts[i + 1] ?? text.length
    const block = text.slice(starts[i], end)
    const jd = text
      .slice(match.index! + match[0].length, end)
      .replace(/^[\s，,；;。]+/, '')
      .trim()
    const names = match[1]
      .split('、')
      .map((x) => x.trim())
      .filter(Boolean)
    return names.map((title) => ({
      company: companyIn(block),
      title,
      city: cityIn(block),
      jd,
      deadline: deadlineIn(block),
      source: '',
    }))
  })
}

export function extractNotice(input: string, csv = false) {
  if (!input.trim()) throw '请先粘贴公告或选择本机附件。'
  if (input.length > textLimit || input.includes('\0'))
    throw '内容过长或格式无法识别，请粘贴 50 万字以内的文字。'
  const text = input.replace(/^\uFEFF/, '').replace(/\r\n?/g, '\n')
  const grid = table(text, csv)
  const rows = grid.length ? grid : prose(text)
  if (!rows.length) throw '请补充岗位名称和招聘要求后重试。'
  if (rows.length > 1000) throw '表格超过 1000 行，请分段处理。'
  const firstTitle = text.search(titlePattern)
  const prefix = firstTitle < 0 ? text : text.slice(0, firstTitle)
  const company = companyIn(prefix)
  const city = cityIn(prefix)
  const deadline = deadlineIn(prefix) || (rows.every((r) => !r.deadline) ? deadlineIn(text) : '')
  for (const row of rows) {
    row.company ||= company
    row.city ||= city
    row.deadline ||= deadline
  }
  const commonCompany = rows.every((r) => r.company === rows[0].company) ? rows[0].company : ''
  const heading = text.split('\n', 1)[0].trim()
  const name =
    /招聘|招录|公告/.test(heading) && !/[,，\t|@：:]/.test(heading) && heading.length <= 96
      ? heading
      : commonCompany
  return {
    rows,
    name,
    url: rows.find((r) => publicPage(r.source))?.source || firstPage(text),
    table: !!grid.length,
  }
}

export function rowIssue(row: NoticeRow, page: string) {
  if (!row.company.trim()) return '缺企业'
  if (!row.title.trim()) return '缺岗位'
  if (/^\d+$/.test(row.company.trim()) || /^(岗位职责|岗位要求|年龄|学历|学位|岗位类别|\d+)$/.test(row.title.trim())) return '请核对错列'
  if (Array.from(row.jd.trim()).length < 4) return '要求不足 4 字'
  if (
    Array.from(row.company).length > 120 ||
    Array.from(row.title).length > 160 ||
    Array.from(row.city).length > 350 ||
    Array.from(row.jd).length > 18000
  )
    return '字段过长'
  if (row.deadline.trim() && !asDeadline(row.deadline)) return '核对截止日期'
  if (row.source.trim() && (!publicPage(row.source) || publicPage(row.source) !== page))
    return '链接与公告不符'
  if (Object.values(row).some((s) => s.includes('\0'))) return '含无效字符'
  return ''
}
