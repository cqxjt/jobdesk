import { observe } from './observe.js'

const ticket = document.querySelector('#ticket')
const scope = document.querySelector('#scope')
const read = document.querySelector('#read')
const status = document.querySelector('#status')
const result = document.querySelector('#result')
const reply = document.querySelector('#reply')
const copy = document.querySelector('#copy')
const roots = {
  boss: 'zhipin.com', zhaopin: 'zhaopin.com', '51job': '51job.com', liepin: 'liepin.com',
  lagou: 'lagou.com', nowcoder: 'nowcoder.com', shixiseng: 'shixiseng.com',
}
const messages = {
  'login-required': '页面要求登录，已停止。',
  'verification-required': '页面要求验证，已停止。',
  blocked: '访问受限，已停止。',
  'layout-changed': '没有找到信息完整的可见岗位卡片，请检查页面。',
  unsupported: '当前页与授权不符，或不支持此页面。',
  timeout: '读取超时，请重新授权。',
}
const keys = ['v', 'op', 'requestId', 'extensionId', 'page', 'limit', 'query', 'city', 'url', 'expiresAt']
const integer = (value, max) => Number.isInteger(value) && value > 0 && value <= max

function parseTicket() {
  let t
  try { t = JSON.parse(ticket.value) } catch { return null }
  if (!t || typeof t !== 'object' || Array.isArray(t) || Object.keys(t).length !== keys.length ||
      !keys.every(k => Object.hasOwn(t, k)) || t.v !== 2 || t.op !== 'jobs.search.visible' ||
      typeof t.requestId !== 'string' || !/^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/i.test(t.requestId) ||
      !integer(t.page, 1000) || !integer(t.limit, 100) ||
      typeof t.query !== 'string' || !t.query.trim() || [...t.query].length > 120 ||
      typeof t.city !== 'string' || [...t.city].length > 60 ||
      typeof t.url !== 'string' || t.url.length > 2500 ||
      !Number.isSafeInteger(t.expiresAt) || t.expiresAt <= Date.now() || t.expiresAt > Date.now() + 120000) return null
  let page
  try { page = new URL(t.url) } catch { return null }
  if (page.protocol !== 'https:' || page.username || page.password || page.port || page.hash ||
      !page.hostname.includes('.') || !/^[a-z0-9.-]+$/i.test(page.hostname) ||
      /(?:^|\.)[0-9]+$|(?:^|\.)(localhost|local|internal)$/i.test(page.hostname)) return null
  const entry = Object.entries(roots).find(([, root]) => page.hostname === root || page.hostname.endsWith('.' + root))
  if (t.extensionId !== 'jobdesk.source.' + (entry?.[0] || 'enterprise')) return null
  return { t, root: entry?.[1] || page.hostname, exact: !entry }
}

ticket.addEventListener('input', () => {
  const parsed = parseTicket()
  result.hidden = true
  reply.value = ''
  read.disabled = !parsed
  if (!parsed) {
    scope.textContent = '请粘贴工作台生成的完整授权，过期后请重新生成。'
    return
  }
  const { t } = parsed
  scope.textContent = [t.url, [t.query, t.city, '第 ' + t.page + ' 页', '最多 ' + t.limit + ' 条'].filter(Boolean).join(' · '),
    '有效至 ' + new Date(t.expiresAt).toLocaleTimeString('zh-CN', { hour12: false })].join('\n')
  status.textContent = '请核对当前页与授权范围一致。仅读取可见卡片，不打开详情。'
})

// Store spent random ticket IDs only, in browser session memory. No page,
// authorization text, search term, receipt or browser credentials are saved.
async function consume(t) {
  const now = Date.now()
  const previous = (await chrome.storage.session.get('spent')).spent || {}
  const spent = Object.fromEntries(Object.entries(previous).filter(([, expiry]) => expiry > now))
  if (spent[t.requestId] || t.expiresAt <= now) return false
  spent[t.requestId] = t.expiresAt
  await chrome.storage.session.set({ spent })
  return true
}

read.addEventListener('click', async () => {
  if (read.disabled) return
  read.disabled = true
  const parsed = parseTicket()
  if (!parsed) {
    status.textContent = '授权无效或已过期，请重新生成。'
    return
  }
  const { t, root, exact } = parsed
  ticket.disabled = true
  status.textContent = '正在核对页面并读取可见岗位…'
  try {
    const [tab] = await chrome.tabs.query({ active: true, currentWindow: true })
    if (!tab?.id || !tab.url || new URL(tab.url).origin !== new URL(t.url).origin) {
      status.textContent = '请回到已授权的 HTTPS 岗位页，再打开扩展。'
      return
    }
    if (!await consume(t)) {
      status.textContent = '授权已使用或过期，请在工作台重新生成。'
      return
    }
    // Only the current top frame, in the isolated extension world. The page
    // never receives the ticket ID or a messaging channel to the desktop.
    const [frame] = await chrome.scripting.executeScript({
      target: { tabId: tab.id, frameIds: [0] },
      world: 'ISOLATED',
      func: observe,
      args: [{ url: t.url, root, exact, page: t.page, limit: t.limit, expiresAt: t.expiresAt }],
    })
    if (!frame?.result || frame.frameId !== 0 || Date.now() >= t.expiresAt) {
      status.textContent = '授权已过期或页面不可读，请重新授权。'
      return
    }
    const data = frame.result
    const envelope = { v: 2, requestId: t.requestId, extensionId: t.extensionId, page: t.page, url: t.url }
    if (data.reason) {
      reply.value = JSON.stringify({ ...envelope, op: 'jobs.stopped', reason: data.reason })
      status.textContent = messages[data.reason] || '已停止读取。'
    } else {
      reply.value = JSON.stringify({ ...envelope, op: 'jobs.observed', authoritative: false, items: data.items, more: data.more })
      status.textContent = '本页观察到 ' + data.items.length + ' 条岗位，等待工作台核对。'
    }
    result.hidden = false
  } catch {
    status.textContent = '此标签页无法读取。请检查扩展权限并重新申请授权。'
  } finally {
    ticket.disabled = false
  }
})

copy.addEventListener('click', async () => {
  if (!reply.value) return
  try {
    await navigator.clipboard.writeText(reply.value)
    status.textContent = '已复制回执，请返回工作台粘贴并校验。'
  } catch {
    reply.focus()
    reply.select()
    status.textContent = '回执已选中，请按 Ctrl+C 复制。'
  }
})
