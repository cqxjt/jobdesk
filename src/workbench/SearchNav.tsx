import { useEffect, useId, useRef, useState, type ReactNode } from 'react'
import {
  ArrowLeft,
  BookOpenCheck,
  Boxes,
  Building2,
  CalendarClock,
  ChevronDown,
  ClipboardList,
  Compass,
  Database,
  Globe2,
  History,
  Inbox,
  Monitor,
  PackageOpen,
  Radio,
  Telescope,
  Timer,
  Workflow,
  type LucideIcon,
} from 'lucide-react'
import type { Page, SearchList, SearchView } from '../data'
import { Button, Heading, useDesk } from '../shared'
import './search-nav.css'

// Same delimiters and required/alternative semantics as modules/jobs/catalog.rs.
export function searchMatcher(query: string) {
  const words = query
    .toLowerCase()
    .split(/[ ，,、\n\t　]+/)
    .filter(Boolean)
  const required = words.filter((w) => w.startsWith('+') && w.length > 1).map((w) => w.slice(1))
  const alternatives = words.filter((w) => !w.startsWith('+') || w.length === 1)
  return (fields: string[]) => {
    if (!words.length) return true
    const text = fields.join('\n').toLowerCase()
    return (
      required.every((w) => text.includes(w)) &&
      (!alternatives.length || alternatives.some((w) => text.includes(w)))
    )
  }
}

// A changed keyword must reset paging in all lists, without overwriting scope-specific filters.
export function searchFilters(page: Page, delta: Partial<Page>): Page {
  const next = { ...page, ...delta }
  if (next.query !== page.query) {
    next.dailyFilters = { ...next.dailyFilters, limit: 20 }
    next.catalogFilters = { ...next.catalogFilters, offset: 0 }
  }
  return next
}

// Routes are in-memory. Switching scope never runs a collector or a model.
const views: Record<SearchView, [string, LucideIcon, string]> = {
  daily: ['本轮岗位', Inbox, '查看最近一轮搜岗结果，待复核岗位尚未通过资格确认。'],
  results: ['采集库', Database, '检索登记来源、公告和浏览器采集的记录。与本轮岗位分开统计。'],
  saved: [
    '库内匹配',
    BookOpenCheck,
    '对已入库的岗位按偏好排序。评价影响展示顺序，不会发起新搜索。',
  ],
  plan: ['每日设置', CalendarClock, '管理本机每日采集范围。来源定时与每日计划分别授权。'],
  sources: ['来源管理', Globe2, '登记公开招聘页，先试采再分批采集。结果进入采集库。'],
  companies: ['企业管理', Building2, '核对公司名称，管理企业的退出、恢复和降频。'],
  discover: ['新发现', Telescope, '核对候选入口和企业线索。未核实的网址不会自动访问。'],
  packs: ['来源包', PackageOpen, '预览和登记更多企业招聘入口。安装来源包不会自动采集。'],
  feeds: ['订阅来源', Radio, '用于联网筛选的公开页面和文件。订阅定时只在本次工作台会话中有效。'],
  notices: ['公告导入', ClipboardList, '从公告和附件中提取岗位，核对后保存至采集库。'],
  browser: ['浏览器采集', Monitor, '通过扩展读取本人授权的当前页。确认后才会录入采集库。'],
  queue: ['模型辅助', Compass, '可选的单次检索或分批协查。需另行发起，日常搜岗不调用模型。'],
  clock: [
    '定时与故障',
    Timer,
    '仅管理登记来源在本次解锁期间的定时任务。每日计划请到「每日设置」调整。',
  ],
  logs: [
    '运行记录',
    History,
    '查看登记来源的采集进度、失败原因和试采记录。每日入口状态请看「每日设置」。',
  ],
}
const lists: SearchList[] = ['daily', 'results', 'saved']
const groups: [string, LucideIcon, SearchView[]][] = [
  ['企业与来源', Boxes, ['companies', 'sources', 'discover', 'packs', 'feeds']],
  ['采集与任务', Workflow, ['plan', 'browser', 'notices', 'queue', 'clock', 'logs']],
]
function isList(view: SearchView): view is SearchList {
  return view === 'daily' || view === 'results' || view === 'saved'
}
export function useSearchNav() {
  const { page, go } = useDesk()
  const view = page.searchView ?? 'daily'
  const list = isList(view) ? view : (page.returnList ?? 'daily')
  function visit(target: SearchView, replace = false) {
    if (target === view) return
    const scope =
      target === 'saved' &&
      page.query &&
      (!page.scope || page.scope === 'mix' || page.scope === 'learning')
        ? 'open'
        : page.scope
    go(
      {
        ...page,
        tab: 'search',
        searchView: target,
        companyQuery: undefined,
        returnList: isList(target) ? target : list,
        scope,
      },
      replace,
    )
  }
  return { view, list, visit }
}
function ToolMenu({ group }: { group: (typeof groups)[number] }) {
  const [title, Icon, items] = group
  const { view, visit } = useSearchNav()
  const [shown, toggle] = useState(false)
  const wrap = useRef<HTMLDivElement>(null)
  const trigger = useRef<HTMLButtonElement>(null)
  const id = useId()
  useEffect(() => {
    if (!shown) return
    function outside(e: PointerEvent) {
      if (!wrap.current?.contains(e.target as Node)) toggle(false)
    }
    function close(e: KeyboardEvent) {
      if (e.key === 'Escape') {
        e.preventDefault()
        toggle(false)
        trigger.current?.focus()
      }
    }
    document.addEventListener('pointerdown', outside)
    document.addEventListener('keydown', close)
    return () => {
      document.removeEventListener('pointerdown', outside)
      document.removeEventListener('keydown', close)
    }
  }, [shown])
  const links = () =>
    Array.from(wrap.current?.querySelectorAll<HTMLButtonElement>('.find-pop button') || [])
  return (
    <div
      className="find-menu"
      ref={wrap}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget)) toggle(false)
      }}
      onKeyDown={(e) => {
        if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return
        e.preventDefault()
        if (!shown) {
          toggle(true)
          requestAnimationFrame(() =>
            links()
              .at(e.key === 'ArrowUp' ? -1 : 0)
              ?.focus(),
          )
          return
        }
        const nodes = links(),
          n = nodes.indexOf(document.activeElement as HTMLButtonElement)
        nodes[
          e.key === 'Home'
            ? 0
            : e.key === 'End'
              ? nodes.length - 1
              : (n + (e.key === 'ArrowUp' ? -1 : 1) + nodes.length) % nodes.length
        ]?.focus()
      }}
    >
      <button
        type="button"
        ref={trigger}
        aria-expanded={shown}
        aria-controls={shown ? id : undefined}
        className={'button find-menu-button' + (items.includes(view) ? ' soft' : '')}
        onClick={() => toggle(!shown)}
      >
        <Icon size={16} aria-hidden />
        {title}
        <ChevronDown size={14} aria-hidden />
      </button>
      {shown && (
        <div id={id} role="group" aria-label={title} className="find-pop">
          {items.map((key) => {
            const [name, ItemIcon] = views[key]
            return (
              <button
                type="button"
                key={key}
                aria-current={view === key ? 'page' : undefined}
                onClick={() => {
                  toggle(false)
                  trigger.current?.focus()
                  visit(key)
                }}
              >
                <ItemIcon size={16} aria-hidden />
                {name}
              </button>
            )
          })}
        </div>
      )}
    </div>
  )
}
export function SearchHeading() {
  const { view } = useSearchNav()
  return (
    <Heading title="岗位搜索" sub={views[view][2]}>
      {groups.map((g) => (
        <ToolMenu key={g[0]} group={g} />
      ))}
    </Heading>
  )
}
export function SearchBar({ children }: { children?: ReactNode }) {
  const { view, list, visit } = useSearchNav()
  return (
    <div className="find-bar">
      {isList(view) ? (
        <div role="group" className="find-scopes" aria-label="岗位查看范围">
          {lists.map((key) => {
            const [label, Icon] = views[key]
            return (
              <button
                key={key}
                type="button"
                aria-pressed={view === key}
                onClick={() => visit(key)}
              >
                <Icon size={16} aria-hidden />
                {label}
              </button>
            )
          })}
        </div>
      ) : (
        <div className="find-crumb">
          <Button icon={ArrowLeft} small kind="text" onClick={() => visit(list, true)}>
            返回列表
          </Button>
          <h2>{views[view][0]}</h2>
        </div>
      )}
      {children && <div className="row wrap-row find-actions">{children}</div>}
    </div>
  )
}
