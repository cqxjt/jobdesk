// chrome.scripting serializes only this function. All page access stays here.
// Never use hidden application state, inputs, datasets or embedded JSON.
export function observe({ url, root, exact, page, limit, expiresAt }) {
  const started = performance.now()
  const expired = () => Date.now() >= expiresAt || performance.now() - started > 3500
  const visible = el => {
    if (!el || el.closest('[hidden],[inert],[aria-hidden="true"],template,noscript')) return false
    const box = el.getBoundingClientRect()
    if (!(box.width && box.height && box.top < innerHeight && box.bottom > 0 &&
          box.left < innerWidth && box.right > 0)) return false
    if (el.checkVisibility && !el.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true })) return false
    for (let p = el; p; p = p.parentElement) {
      const s = getComputedStyle(p)
      if (s.display === 'none' || s.visibility !== 'visible' || s.opacity === '0' || s.contentVisibility === 'hidden') return false
      if (p !== el && /(auto|scroll|hidden|clip)/.test(s.overflow + s.overflowY + s.overflowX)) {
        const clip = p.getBoundingClientRect()
        if (box.top >= clip.bottom || box.bottom <= clip.top || box.left >= clip.right || box.right <= clip.left) return false
      }
    }
    return true
  }
  const find = (parent, selector) => {
    for (const el of parent.querySelectorAll(selector)) if (visible(el)) return el
    return null
  }
  const raw = el => (el?.innerText || '').trim()
  const stop = reason => ({ reason })
  const here = new URL(location.href)
  if (expired()) return stop('timeout')
  if (here.origin !== new URL(url).origin || here.protocol !== 'https:' || here.username || here.password ||
      here.port || document.visibilityState !== 'visible') return stop('unsupported')
  const gate = () => {
    if (/\/(?:captcha|verify|challenge|security-check)(?:[/.]|$)/i.test(here.pathname) ||
        find(document, 'iframe[src*="captcha" i],iframe[src*="verify" i],.geetest_panel,.geetest_holder,.nc-container,#captcha,[class*="captcha" i],[id*="captcha" i]'))
      return 'verification-required'
    if (/\/(?:login|signin|passport|register)(?:[/.]|$)/i.test(here.pathname) ||
        find(document, 'input[type="password"],input[autocomplete="one-time-code"],.login-dialog,.login-mask,.login-box,.login-panel,.login-modal,.login-container,iframe[src*="/login" i]'))
      return 'login-required'
    const warnings = document.querySelectorAll('h1,h2,h3,[role="alert"],[role="dialog"],.error-page,.verify-wrap,.login-tip,.security-check,.access-denied,body > p,body > pre,body > div:only-child:not(:has(a)),.mask,.modal,.empty-tip,.error-tip')
    let info = document.title.slice(0, 200)
    for (const el of warnings) {
      if (visible(el)) info += '\n' + raw(el).slice(0, 400)
      if (info.length > 4000) break
    }
    if (/人机验证|安全验证|请完成验证|滑块验证|访问验证|拖动滑块|验证码验证|captcha|verify you are human/i.test(info)) return 'verification-required'
    if (/请先登录|请登录后|登录(?:后|即可|才能)(?:查看|继续)|扫码登录|登录注册|sign in to continue/i.test(info)) return 'login-required'
    if (/访问受限|访问被拒|请求频繁|访问异常|禁止访问|访问过于频繁|异常流量|access denied|forbidden|too many requests|^403\b/i.test(info)) return 'blocked'
    return ''
  }
  const ids = /^(id|jobid|job_id|jobnumber|jobno|positionid|position_id|postid|jobadid|positioncode|recruitid|jobcode)$/i
  const filters = /^(query|keyword|keywords|kw|k|city|cityid|citycode|workcity|page|p|pageno|pagenum|pagesize)$/i
  const unsafe = /(?:^|[/._-])(?:token|accesstoken|refreshtoken|idtoken|session|sessionid|jsessionid|securityid|secret|password|auth|authorization|cookie|login|resume|apply|chat|captcha|verify|passport|signin|account|message|submit)(?:$|[/._-])/i
  function clean(link, scope = false) {
    if (!link || link.startsWith('#')) return ''
    let u
    try { u = new URL(link, location.href) } catch { return '' }
    if (u.protocol !== 'https:' || u.username || u.password || u.port || u.hash ||
        !(u.hostname === root || (!exact && u.hostname.endsWith('.' + root))) ||
        !/^[/a-z0-9_.~-]+$/i.test(u.pathname) || unsafe.test(u.pathname)) return ''
    const out = new URL(u.origin + u.pathname)
    for (const [key, value] of u.searchParams) {
      if (ids.test(key) && /^[\w-]{1,96}$/.test(value)) out.searchParams.append(key, value)
      else if (scope && filters.test(key) && /^[\p{L}\p{N} +#._,-]{0,120}$/u.test(value)) out.searchParams.append(key, value)
    }
    return out.href.length <= 2500 ? out.href : ''
  }
  if (clean(here.href, true) !== url) {
    if (/\/(?:login|signin|passport|register)(?:[/.]|$)/i.test(here.pathname)) return stop('login-required')
    if (/\/(?:captcha|verify|challenge|security-check)(?:[/.]|$)/i.test(here.pathname)) return stop('verification-required')
    return stop('unsupported')
  }
  const reason = gate()
  if (reason) return stop(reason)
  const active = find(document, '[aria-current="page"],.page .active,.pagination .active,.options-pages .selected,.ant-pagination-item-active,.el-pager .is-active')
  if (active && /^\d+$/.test(raw(active)) && Number(raw(active)) !== page) return stop('unsupported')

  // Read individual public fields within each card. Never combine a list
  // selection with a separate details panel or infer a missing employer.
  const profiles = {
    'zhipin.com': ['.job-card-wrapper,.job-card-box,.job-list-box > li,.job-card-left,.job-card-body',
      '.job-name,.job-title,.job-name-box .name',
      '.company-name,.boss-name .company-name,.company-info .company-name,.company-name-text',
      '.job-area,.job-area-wrapper,.job-location', '.salary,.job-salary'],
    'zhaopin.com': ['.joblist-box__item,.joblist-box__iteminfo,.jobinfo,.job-item,.positionlist__listitem,.contentpile__content__wrapper',
      '.jobinfo__name,.jobinfo__top a,.job-name,.job-title,.contentpile__content__wrapper__item__info__box__jobname__title',
      '.companyinfo__name,.companyinfo__name a,.company-name,.companyName,.company__name,.company-name-box',
      '.jobinfo__other-info-item,.jobinfo__city,.jobinfo__other-info span:first-child,.job-area,.job-city',
      '.jobinfo__salary,.jobinfo__salary-top,.job-salary,.salary'],
    '51job.com': ['.joblist-item,.joblist-item-job,.j_joblist .e,.joblist .e,.job-list-item',
      '.jname,.t1 a,.job-title,.job-name', '.cname,.cname a,.t2 a,.company-name', '.jarea,.t3,.job-area', '.sal,.t4,.salary'],
    'liepin.com': ['.job-card-pc-container,.job-card-pc,.job-card-wrap,.job-card',
      '.job-title,.job-name,.job-title-box .ellipsis-1', '.company-name,.company-title', '.job-dq,.job-area', '.job-salary,.salary'],
    'lagou.com': ['.con_list_item,[class*="item__"],.position-item',
      '.position_link h3,[class*="p-top"] a,.position-name', '.company_name a,[class*="company-name"]', '.add,[class*="p-top"] .address', '.money,[class*="money"]'],
    'nowcoder.com': ['.recruitment-list-item,.job-list-item,.job-card,.job-item,.position-card',
      '.job-title,.job-name,.position-name', '.company-name,.company-title,.company-info a', '.job-city,.job-location,.address', '.salary,.job-salary'],
    'shixiseng.com': ['.intern-wrap,.intern-item,.internship-item,.intern-list li',
      '.intern-name,.intern-detail__job a,.job-name', '.company-name,.company-box a,.company-name-box', '.city,.intern-city,.job-area', '.day,.salary,.intern-salary'],
  }
  const [cards, titles, names, cities, pay] = profiles[root] || ['', '', '', '', '']
  const selectors = (...parts) => parts.filter(Boolean).join(',')
  const cardSelector = selectors(cards, '.job-card,.position-card,.job-item,.position-item,.job-list-item,.position-list-item,.recruitment-item,.posting,.job-row,.open-position,[itemtype$="/JobPosting"],[class*="jobCard"],[class*="positionItem"],table tbody tr,.job-list > li,.position-list > li,.jobs > li')
  const titleSelector = selectors(titles, '.job-name,.job-title,.position-title,.position-name,.posting-title,[itemprop="title"],[class*="jobTitle"],[class*="positionName"],h3,h4')
  const companySelector = selectors(names, '.company-name,.company-title,.employer-name,.org-name,[itemprop="hiringOrganization"],[class*="companyName"]')
  const linkSelector = 'a[href*="/job" i],a[href*="/position" i],a[href*="/post" i],a[href*="/recruit" i],a[href*="/intern" i],a[href*="jobid=" i],a[href*="positionid=" i],a[href*="jobs.zhaopin.com/" i],a[href*="jobs.51job.com/" i]'
  // A jobs hostname alone is not evidence of a vacancy. In particular,
  // jobs.51job.com/all/co*.html is an employer profile on the same host.
  const employer = selectors(companySelector, '.comp,.company,.company-info,.companyinfo,.company-box,.company_name')
  const detailHref = link => {
    if (!link || !visible(link) || link.closest(employer)) return ''
    const source = clean(link.getAttribute('href'))
    if (!source || source === clean(here.href)) return ''
    const { hostname, pathname, searchParams } = new URL(source)
    if (/^(?:company|companies|gongsi|employer|corp|profile)\./i.test(hostname) ||
        /\/(?:company|companies|gongsi|employers?|corp|com|profile|brand|search|list|index|category|recommend|apply|chat|resume)(?:[/.?_-]|$)/i.test(pathname)) return ''
    if (root === '51job.com' && /\/co[\w-]*\.html?$/i.test(pathname)) return ''
    if (hostname === 'jobs.51job.com' && /^\/[\w-]+\/\d+\.html?$/i.test(pathname)) return source
    if (hostname === 'jobs.zhaopin.com' && /^\/(?:CC[\w-]*J[\w-]+|ZP[\w-]+|\d+)\.html?$/i.test(pathname)) return source
    const route = pathname.match(/\/(?:jobs?|job[_-]?details?|positions?|position[_-]?detail|postings?|posts?|interns?|recruit(?:ment)?|openings?|careers?)(?:\/(?:school|social))?(?:\/detail)?(?:\/([\w-]+))?(?:\.s?html?)?\/?$/i)
    if (!route) return ''
    // clean() only retains public job identifiers in a detail URL.
    if (searchParams.toString()) return source
    const id = route[1]
    return id && !/^(?:details?|jobs?|all|home|school|social|more|latest|hot|listing|overview|employers?)$/i.test(id) ? source : ''
  }
  const resolveLink = (card, heading) => {
    const primary = heading?.closest('a[href]') || (heading && find(heading, 'a[href]')) ||
      card.closest('a[href]')
    if (primary) {
      const source = detailHref(primary)
      return source ? { link: primary, source } : null
    }
    // A separate details link is usable only if it unambiguously identifies
    // the same card. Do not borrow a company or a neighbouring vacancy.
    let candidate = null
    let onlySource = ''
    for (const link of card.querySelectorAll('a[href]')) {
      const source = detailHref(link)
      if (!source) continue
      if (onlySource && onlySource !== source) return null
      onlySource = source
      if (heading && raw(link) !== raw(heading) && !/^(?:查看)?(?:职位|岗位|招聘)?详情$/.test(raw(link))) continue
      candidate = { link, source }
    }
    return candidate
  }
  const sanitize = (text, max) => {
    if (!text || /(?:cookie|password|token|secret|session|securityid|authorization|resume|账号|密码|简历内容)\s*[:=：]|bearer\s+\S+/i.test(text)) return ''
    return [...text.replace(/https?:\/\/\S+/gi, '').replace(/[\w.+-]+@[\w.-]+|\b1[3-9]\d{9}\b/g, '［联系方式略］')
      .replace(/@/g, '＠').replace(/\s+/g, ' ').trim()].slice(0, max).join('')
  }
  const field = (card, selector, max = 350) => sanitize(raw(find(card, selector)), max)
  const siteCompany = exact ? field(document, 'header .company-name,header .organization-name,.career-header .company-name,.company-header h1,.company-info h1,[itemprop="hiringOrganization"] [itemprop="name"]', 120) : ''
  const rows = new Set()
  for (const node of document.querySelectorAll(cardSelector + ',' + linkSelector)) {
    if (expired()) return stop('timeout')
    if (!visible(node)) continue
    const card = node.matches(cardSelector) ? node : node.closest(cardSelector + ',li,article,tr') || (exact ? node : null)
    if (card && visible(card)) rows.add(card)
    if (rows.size >= 500) break
  }
  const items = []
  const seen = new Set()
  let more = false
  for (const card of rows) {
    if (expired()) return stop('timeout')
    const heading = (titles && find(card, titles)) || find(card, titleSelector)
    const match = resolveLink(card, heading)
    if (!match || seen.has(match.source)) continue
    const { link, source } = match
    const title = sanitize(raw(heading || link).split('\n')[0], 160)
    const company = field(card, companySelector, 120) || siteCompany
    if (!title || !company || title === company || /^(查看|详情|立即申请|投递|沟通|收藏|更多)/.test(title)) continue
    const city = field(card, selectors(cities, '.city,.location,.job-location,.position-city,[itemprop="jobLocation"]'))
    const salary = field(card, selectors(pay, '.salary,.job-salary,.pay,[itemprop="baseSalary"]'))
    const detail = field(card, '.job-description,.job-desc,.position-desc,.job-requirements,.job-detail-text,[itemprop="description"]', 2500)
    const tags = field(card, '.tag-list,.job-tags,.tags,.jobinfo__other-info,.job-labels,.requirements,.job-conditions,.job-attributes,.position-labels', 650)
    const jd = [...new Set([title, city, salary, tags, detail].filter(Boolean))].join(' · ')
    if ([...jd].length < 4) continue
    if (items.length >= limit) { more = true; break }
    seen.add(source)
    items.push({ title, company, source, city, pay: salary, jd, notes: '当前页可见岗位卡片，详情待核' })
  }
  if (!items.length) return stop('layout-changed')
  if (expired()) return stop('timeout')
  return { items, more: more || !!find(document, 'a[rel="next"],.pagination .next:not(.disabled),.ant-pagination-next:not(.ant-pagination-disabled)') }
}
