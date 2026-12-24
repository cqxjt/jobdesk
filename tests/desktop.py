"""Exercise production React against Rust with an isolated generated fixture.
Only the model provider and native window/transport are emulated. No external transmissions.
"""
import base64, json, os, subprocess, threading, http.server, time
from pathlib import Path
from urllib.parse import urlparse
import pymupdf
from playwright.sync_api import sync_playwright

root=Path(__file__).resolve().parents[1]
out=Path(os.environ.get("JOBDESK_QA",str(root/"test-output")))
out.mkdir(parents=True,exist_ok=True)
bridge=Path(os.environ.get('CARGO_TARGET_DIR',str(root/"src-tauri/target")))/"release/examples/qa_bridge.exe"
assert bridge.is_file() and (root/'dist/index.html').is_file()
import tempfile
bench=tempfile.TemporaryDirectory()
bench_file=Path(bench.name)/"JobdeskBench"/"status.json"
bench_file.parent.mkdir()
extra=tempfile.TemporaryDirectory() if os.environ.get('JOBDESK_QA_EXTENDED')=='1' else None
proc=subprocess.Popen([str(bridge)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,encoding='utf8',
 env={**os.environ,'LOCALAPPDATA':bench.name,**({'JOBDESK_QA_MCP_DIR':extra.name} if extra else {})})
doc=pymupdf.open()
for i in range(2):
 p=doc.new_page(width=595,height=842)
 p.insert_text((65,95),'Lumen   |   Product Operations',fontsize=21,color=(.12,.27,.50))
 p.insert_text((65,145),'SYNTHETIC FIXTURE      '+str(i+1),fontsize=13,color=(.32,.43,.59))
 p.insert_text((65,250),'产品需求梳理与用户反馈记录',fontname='china-s',fontsize=16)
proc.stdin.write(base64.b64encode(doc.tobytes()).decode()+'\n')
proc.stdin.flush()
assert proc.stdout.readline().strip()=='READY'
doc.close()

def invoke(req):
 proc.stdin.write(json.dumps(req,ensure_ascii=False)+'\n')
 proc.stdin.flush()
 return json.loads(proc.stdout.readline())
def state():return invoke({'op':'state'})['ok']
class Local(http.server.SimpleHTTPRequestHandler):
 calls=0
 hold=threading.Event()
 entered=threading.Event()
 release=threading.Event()
 def __init__(self,*a,**kw):super().__init__(*a,directory=str(root/'dist'),**kw)
 def log_message(self,*args):pass
 def do_POST(self):
  if self.path!='/v1/chat/completions':self.send_error(400);return
  r=self.rfile.read(int(self.headers['content-length'])).decode()
  assert 'person@example.org' not in r and '测试同学' not in r
  web=json.loads(r)['model']=='search-fixture'
  assert self.headers.get('authorization')==('Bearer second-token' if web else 'Bearer qa-fake-token')
  Local.calls+=1
  if Local.hold.is_set():
   Local.entered.set()
   Local.release.wait(80)
  if web:
   assert 'NO_WEB_SEARCH' in r and '工单记录' not in r
   reply=json.dumps([dict(company='未央智造',title='AI 体验运营',city='厦门',jd='专业不限，接受应届毕业生，参与业务流程梳理。',source='https://example.org/jobs/101',confirmed='fake',source_ok=True,approval='invalid')],ensure_ascii=False)
  else:reply='个人项目    对照工单与用户反馈，逐项整理需求。'
  body=json.dumps({'choices':[{'message':{'content':reply}}]},ensure_ascii=False).encode()
  self.send_response(200)
  self.send_header('Content-Type','application/json; charset=utf-8')
  self.send_header('Content-Length',str(len(body)));self.end_headers()
  try:self.wfile.write(body)
  except (ConnectionError,OSError):pass
server=http.server.ThreadingHTTPServer(('127.0.0.1',0),Local)
threading.Thread(target=server.serve_forever,daemon=True).start()
origin='http://127.0.0.1:'+str(server.server_port)
errors=[];outsiders=[];overflows=[]
def test(page):
 page.on('pageerror',lambda e:errors.append(str(e)[:300]))
 page.on('request',lambda req:outsiders.append(req.url[:80]) if urlparse(req.url).scheme.startswith('http') and not req.url.startswith(origin+'/') else None)
 page.route('**/*',lambda route:route.continue_() if route.request.url.startswith((origin+'/','blob:','data:')) else route.abort())
 page.expose_function('deskTest',invoke)
 page.add_init_script("""window.__TAURI_INTERNALS__={invoke:async (cmd,params)=>{if(cmd!=='desk')throw 'wrong command';let result=await window.deskTest(params.request); if('error' in result)throw result.error;return result.ok}}""")
 page.set_default_timeout(5000)
 page.goto(origin+'/')
 def exact(t):return page.get_by_text(t,exact=True)
 def has(t):exact(t).first.wait_for()
 def click(t):page.get_by_role('button',name=t,exact=True).first.click()
 def btn(t):return page.get_by_role('button',name=t,exact=True).first
 def nav(t):page.locator('nav button').filter(has_text=t).first.click()
 def snap(n):
  page.wait_for_timeout(125)
  page.screenshot(path=str(out/(n+'.png')),animations="disabled")
  overflow=page.evaluate("""()=>Array.from(document.querySelectorAll('.workspace,.workspace .card,.modal-body,.modal,.sidebar,.sidebar nav,.pills,.table-line,.message-list,.letter,.file-line,.mode-option,.filter-bar,.projection,.step')).filter(e=>e.clientWidth&&(e.scrollWidth-e.clientWidth>3)).map(e=>[e.className,e.scrollWidth-e.clientWidth])""")
  if overflow:overflows.append([n,overflow[:8]])
 def dismiss():
  page.keyboard.press('Escape')
  page.locator('dialog').wait_for(state='hidden')
 has('今天')
 assert state()['mode']=='review' and len(state()['jobs'])==8
 snap('home')
 def enter_search():
  nav('岗位搜索')
  page.get_by_role('heading',level=1,name='岗位搜索',exact=True).wait_for()
 def search_view(t):
  sources=('企业管理','来源管理','新发现','来源包','订阅来源')
  tasks=('每日设置','公告导入','浏览器采集','模型辅助','定时与故障','运行记录')
  if t in sources+tasks:
   click('企业与来源' if t in sources else '采集与任务')
   page.locator('.find-pop').get_by_role('button',name=t,exact=True).click()
  else:
   if btn('返回列表').is_visible():click('返回列表')
   page.locator('.find-scopes').get_by_role('button',name=t,exact=True).click()
 if os.environ.get('JOBDESK_QA_HUB')=='1':
  sidebar=page.locator('nav[aria-label=工作台]')
  assert sidebar.get_by_role('button',name='岗位搜索',exact=True).count()==1,'expected one unified search entry'
  for x in ['每日搜岗','搜索中心','广撒网搜岗','发现岗位']:
   assert not sidebar.get_by_text(x,exact=True).count(),x
  before=state()
  page.evaluate("""()=>{const host=window.__TAURI_INTERNALS__, send=host.invoke;window.ops=[]
   host.invoke=(cmd,args)=>{window.ops.push(args.request.op);return send(cmd,args)}}""")
  page.locator('.today-title button').filter(has_text='岗位搜索').click()
  has('测试产品运营')
  assert page.locator('h1').all_text_contents()==['岗位搜索']
  for width,height in [(1280,795),(1024,670),(950,640),(830,570)]:
   page.set_viewport_size(dict(width=width,height=height))
   snap('hub-'+str(width))
   click('企业与来源')
   pop=page.locator('.find-pop')
   pop.wait_for()
   bounds=pop.bounding_box()
   assert bounds['x']>=0 and bounds['x']+bounds['width']<=width and bounds['y']+bounds['height']<=height,bounds
   snap('tools-'+str(width))
   page.keyboard.press('Escape')
   pop.wait_for(state='hidden')
   assert btn('企业与来源').evaluate('el=>el===document.activeElement')
  page.set_viewport_size(dict(width=1280,height=795))
  field=page.get_by_role('searchbox')
  field.fill('产品 运营 +上海')
  assert page.locator('.day-results article').count()==1
  field.fill('产品，运营 +广州')
  has('此范围暂无岗位')
  field.fill('产品运营')
  page.get_by_label('有数字薪资').check()
  search_view('采集库');has('未匹配到岗位')
  assert field.input_value()=='产品运营'
  search_view('来源管理')
  btn('登记来源').wait_for()
  click('返回列表');has('未匹配到岗位')
  assert field.input_value()=='产品运营'
  search_view('库内匹配')
  btn('排序与学习').wait_for()
  assert field.input_value()=='产品运营'
  page.locator('[aria-label="库内分类"] button').filter(has_text='已投及归档').click()
  field.fill('运营，直播 +厦门')
  item=page.locator('.learn-open')
  assert item.count()==1
  item.first.click()
  has('岗位简介')
  page.locator('.crumb button').click()
  btn('排序与学习').wait_for()
  assert field.input_value()=='运营，直播 +厦门' and item.count()==1
  field.fill('产品运营')
  search_view('本轮岗位')
  has('测试产品运营')
  assert field.input_value()=='产品运营' and page.get_by_label('有数字薪资').is_checked()
  for view,expected in [('每日设置','暂停搜岗'),('模型辅助','单次检索'),('订阅来源','添加来源'),('浏览器采集','生成一次性授权'),('定时与故障','开启本次定时'),('运行记录','暂无运行记录')]:
   search_view(view)
   has(expected)
   assert page.locator('h1').all_text_contents()==['岗位搜索']
   snap('tool-'+view)
  click('返回列表');has('测试产品运营')
  nav('岗位库')
  page.locator('.page-header').get_by_role('button',name='岗位搜索',exact=True).click()
  has('测试产品运营')
  assert not field.input_value()
  assert not page.get_by_label('有数字薪资').is_checked()
  assert not outsiders and not errors and not overflows,(outsiders,errors,overflows)
  ops=page.evaluate('window.ops')
  assert not set(ops).intersection({'daily_run','queue_start','search_start','search_arm','dispatch','ask','run','search_import','daily_add','worker_codex','worker_dsh'}),ops
  after=state()
  for key in ('jobs','scheduling','files','packets','revision'):assert before[key]==after[key],key
  assert Local.calls==0
  print('PASS one search route; scopes, filters, menus, toolbar, keyboard, return, layouts and read-only navigation',flush=True)
  return
 if os.environ.get('JOBDESK_QA_DAILY')=='1':
  page.locator('.today-title button').filter(has_text='岗位搜索').click()
  page.get_by_role('heading',name='企业推荐',exact=False).wait_for()
  has('测试产品运营')
  assert not page.get_by_text('测试售前工程师').count()
  for w,h in [(1280,795),(950,640),(830,570)]:
   page.set_viewport_size(dict(width=w,height=h))
   snap('daily-'+str(w))
  page.set_viewport_size(dict(width=1280,height=795))
  click('每日设置')
  click('暂停搜岗');has('恢复搜岗')
  click('恢复搜岗');has('暂停搜岗')
  click('返回列表')
  click('查看岗位')
  assert not btn('加入岗位库').is_enabled()
  click('预览简历')
  page.locator('dialog .day-text').wait_for()
  assert btn('另存 Word').is_enabled()
  click('返回岗位');click('忽略此岗')
  has('此范围暂无岗位')
  click('已忽略 1');click('恢复');has('还没有忽略的岗位');dismiss()
  nav('今日安排');enter_search()
  page.get_by_role('searchbox').fill('产品运营')
  click('查看岗位')
  page.locator('dialog input[type=checkbox]').check()
  click('加入岗位库')
  page.wait_for_timeout(450)
  assert len(state()['jobs'])==9
  page.locator('.crumb button').click()
  has('测试产品运营')
  assert page.get_by_role('searchbox').input_value()=='产品运营'
  click('查看岗位')
  btn('查看库内记录').wait_for()
  dismiss()
  assert not outsiders and not errors and not overflows,(outsiders,errors,overflows)
  print('PASS daily page navigation, layouts, schedule controls, exclusion, preview, ignore/restore and explicit save in test vault')
  return
 if os.environ.get('JOBDESK_SEARCH06')=='1':
  enter_search();search_view('采集库')
  has('还没有本地岗位记录')
  search_view('来源包')
  btn('安装内置包').wait_for()
  snap('packs')
  click('安装内置包')
  page.locator('.sc-page input[type=checkbox]:enabled').first.wait_for()
  assert len(invoke({'op':'search_status'})['ok']['sources'])==25
  search_view('浏览器采集')
  assert btn('生成一次性授权').is_disabled()
  snap('browser')
  search_view('公告导入')
  area=page.locator('.sc-notices')
  with pymupdf.open() as fixture:
   fixture.new_page().insert_text((42,60),'NOTICE PDF fixture')
   area.locator('input[type=file]').set_input_files(dict(name='notice.pdf',mimeType='application/pdf',buffer=fixture.tobytes()))
   page.wait_for_function("()=>document.querySelector('.sc-notices textarea').value.includes('NOTICE PDF fixture')")
  click('清空')
  area.locator('textarea').first.fill('企业名称\t岗位名称\t工作地点\t岗位要求\t截止日期\n合成智造\t机器人产品助理\t深圳\t专业不限，计算机专业优先，底薪9000元\t2099-12-01')
  click('提取岗位')
  area.get_by_placeholder('如某高校就业网',exact=False).fill('合成高校就业网')
  area.get_by_placeholder('https://',exact=False).first.fill('https://univ.example.org/notice/1')
  snap('notice')
  area.get_by_label('勾选第 1 行').check()
  area.locator('input[type=checkbox]').last.check()
  click('导入所选 (1)')
  page.get_by_text('已录入搜索库',exact=False).wait_for()
  search_view('新发现')
  btn('核对官网').wait_for()
  snap('leads')
  search_view('采集库')
  page.locator('.sc-result .sc-job').first.wait_for()
  query=page.get_by_role('searchbox')
  query.fill('产品 运营 +广州')
  has('未匹配到岗位')
  query.fill('产品 运营 +深圳')
  page.locator('.sc-result .sc-job').first.wait_for()
  query.fill('')
  page.locator('.sc-result .sc-job').first.click()
  btn('忽略此岗').wait_for()
  snap('screen')
  click('忽略此岗')
  page.locator('dialog').wait_for(state='hidden')
  page.get_by_label('按岗位状态筛选').select_option(value='exited')
  page.locator('.sc-result .sc-job').first.click()
  click('恢复此岗')
  page.locator('dialog').wait_for(state='hidden')
  search_view('企业管理')
  click('按名称排除')
  page.get_by_placeholder('填写页面上的企业名称').fill('合成智造')
  page.locator('dialog select').select_option(value='excluded')
  click('保存调整')
  page.locator('dialog').wait_for(state='hidden')
  assert invoke({'op':'search_results'})['ok']['total']==0
  snap('companies')
  for width in (830,1280):
   page.set_viewport_size(dict(width=width,height=720))
   for name in ('企业管理','来源包','浏览器采集','公告导入','采集库'):
    search_view(name)
    snap('search06-'+str(width)+'-'+name)
  assert Local.calls==0 and not outsiders and not errors and not overflows,(outsiders,errors,overflows)
  assert len(state()['jobs'])==8
  print('PASS search 0.6 UI, pack, notice, company lead, single-job exit and restore, company block, two layouts')
  return
 if os.environ.get('JOBDESK_WIDE_ONLY')=='1':
  # Exercise the local catalog without triggering the collector or the old queue.
  before=state()
  size=page.viewport_size
  page.evaluate("""()=>{
    const host=window.__TAURI_INTERNALS__, send=host.invoke
    window.searchOps=[]
    window.endSearchCheck=()=>{host.invoke=send;return window.searchOps.map(x=>x.op)}
    host.invoke=(cmd,args)=>{
      window.searchOps.push(args.request)
      return send(cmd,args)
    }
  }""")
  enter_search();search_view('采集库')
  has('还没有本地岗位记录')
  assert btn('送入岗位库复核').is_disabled()
  search=invoke({'op':'search_status'})['ok']
  assert not search['running'] and not search['armed'] and search['total']==0
  assert search['strategies']==[] and btn('保存策略').is_disabled()
  snap('search-center')
  page.get_by_label('常用关键词',exact=True).select_option(label='AI 应用落地')
  assert '智能体' in page.get_by_role('searchbox').input_value()
  has('未匹配到岗位')
  click('重置')
  has('还没有本地岗位记录')
  search_view('来源管理')
  assert page.get_by_label('选择来源 BOSS 直聘 人工核查',exact=True).is_disabled()
  inventory=page.locator('.sc-extensions')
  inventory.locator('summary').click()
  driver=next(x for x in search['extensions'] if x['id']=='jobdesk.source.structured')
  click('停用'+driver['name'])
  btn('启用'+driver['name']).wait_for()
  disabled=invoke({'op':'search_status'})['ok']
  assert [x['id'] for x in disabled['extensions'] if x['mode']=='builtin' and not x['enabled']]==[driver['id']]
  snap('extension-disabled')
  click(driver['name']+'恢复上次配置为启用')
  btn('停用'+driver['name']).wait_for()
  assert invoke({'op':'search_status'})['ok']['sources']==search['sources']
  inventory.locator('summary').click()
  click('登记来源')
  dialog=page.get_by_role('dialog')
  dialog.get_by_label('企业或平台名称',exact=True).fill('样例星河工厂')
  url=dialog.get_by_label('公开招聘页',exact=True)
  url.fill('http://example.org/jobs')
  assert btn('保存来源').is_disabled()
  url.fill('https://example.org/jobs')
  dialog.get_by_label('标签',exact=True).fill('离线验收')
  click('保存来源')
  dialog.wait_for(state='hidden')
  saved=invoke({'op':'search_status'})['ok']
  assert len(saved['sources'])==len(search['sources'])+1
  entry=next(s for s in saved['sources'] if s['name']=='样例星河工厂')
  assert entry['tags']=='离线验收' and entry['url']=='https://example.org/jobs'
  assert not entry['enabled'] and not entry['verified']
  if btn('关闭提示').is_visible(): click('关闭提示')
  page.get_by_role('searchbox',name='搜索企业、标签或网址').fill('星河 离线验收')
  assert page.locator('.sc-source').count()==1
  page.get_by_label('选择来源 样例星河工厂 结构化页面',exact=True).check()
  snap('search-sources')
  click('配置定时')
  assert dialog.get_by_role('button',name='保存配置').is_disabled()
  dismiss()
  click('试采首页')
  assert dialog.get_by_role('button',name='试采首页').get_attribute('aria-pressed')=='true'
  assert dialog.get_by_role('button',name='确认试采').is_enabled()
  dialog.get_by_role('button',name='仅看已选').click()
  assert dialog.locator('.sc-source').count()==1
  snap('search-probe')
  page.set_viewport_size(dict(width=830,height=570))
  snap('search-probe-narrow')
  dismiss()
  search_view('定时与故障')
  assert btn('开启本次定时').is_disabled()
  snap('search-clock-narrow')
  search_view('采集库')
  page.get_by_label('按来源筛选').select_option(value=entry['id'])
  page.get_by_label('按岗位状态筛选').select_option(value='changed')
  page.get_by_role('searchbox').fill('交付')
  page.wait_for_function("id=>window.searchOps.some(x=>x.op==='search_results'&&x.query==='交付'&&x.source===id&&x.filter==='changed')",arg=entry['id'])
  has('未匹配到岗位')
  snap('search-filter-narrow')
  click('保存策略')
  assert dialog.get_by_role('button',name='确认保存').is_disabled()
  dialog.get_by_label('策略名称',exact=True).fill('星河交付变化')
  snap('search-strategy-narrow')
  click('确认保存')
  dialog.wait_for(state='hidden')
  saved_view=invoke({'op':'search_status'})['ok']
  strategy,=saved_view['strategies']
  assert strategy['id'] and strategy['name']=='星河交付变化'
  assert (strategy['query'],strategy['source'],strategy['filter'])==('交付',entry['id'],'changed')
  assert {**saved_view,'strategies':[]}==saved
  click('重置')
  has('还没有本地岗位记录')
  assert btn('保存策略').is_disabled()
  # Re-open the page to verify that strategies come from the Rust store.
  nav('今日安排')
  enter_search();search_view('采集库')
  has('还没有本地岗位记录')
  chooser=page.get_by_label('已保存的策略',exact=True)
  cursor=page.evaluate('()=>window.searchOps.length')
  chooser.select_option(label='星河交付变化')
  has('未匹配到岗位')
  assert page.get_by_role('searchbox').input_value()=='交付'
  assert page.get_by_label('按来源筛选').input_value()==entry['id']
  assert page.get_by_label('按岗位状态筛选').input_value()=='changed'
  replay=page.evaluate("n=>window.searchOps.slice(n).filter(x=>x.op==='search_results')",cursor)
  assert replay and replay[-1]==dict(op='search_results',query='交付',source=entry['id'],filter='changed',offset=0),replay
  click('移除策略')
  click('确认移除')
  dialog.wait_for(state='hidden')
  chooser.wait_for(state='detached')
  assert page.get_by_role('searchbox').input_value()=='交付'
  search_view('运行记录')
  has('暂无运行记录')
  page.set_viewport_size(size)
  ops=page.evaluate("()=>window.endSearchCheck()")
  assert set(ops)<={'daily_view','daily_progress','search_status','search_results','search_add','search_save_strategy','search_remove_strategy','mcp_status','state','search_extension_set','search_extension_restore'},ops
  assert ops.count('search_extension_set')==ops.count('search_extension_restore')==1
  assert ops.count('search_save_strategy')==ops.count('search_remove_strategy')==1
  assert ops.count('search_add')==1 and Local.calls==0
  assert invoke({'op':'search_status'})['ok']==saved
  after=state()
  for key in ('revision','scheduling','jobs','packets','files'):
   assert after[key]==before[key],key
  print('PASS search center - isolated registry, local filters, no network or model, legacy queue unchanged',flush=True)
  search_view('模型辅助')
  btn('预览本轮').wait_for()
  assert btn('预览本轮').is_disabled()
  snap('wide')
  for name in ('蔚来','腾讯'):
   page.get_by_label('选择 '+name,exact=True).check()
  click('预览本轮')
  snap('preview')
  click('启动本轮')
  btn('暂停').wait_for()
  assert len(state()['scheduling']['current']['tasks'])==2
  assert btn('开始检索').is_disabled()
  snap('started')
  click('暂停')
  btn('继续本轮').wait_for()
  assert state()['scheduling']['current']['paused']
  click('继续本轮')
  click('结束本轮')
  click('确认结束')
  has('上轮结果')
  bench_raw=dict(schema=1,total=5500,local=5000,model=0,batches=10,done=0,keep=0,review=0,reject=3000,missing=400,intern=1600)
  bench_file.write_text(json.dumps(bench_raw),encoding='utf8')
  for key in ['模型训练','库内匹配','岗位库','模型辅助']:
   if key in ('库内匹配','模型辅助'):
    enter_search();search_view(key)
   else:nav(key)
   page.wait_for_timeout(180)
   assert not exact('页面加载中断').count(),key
   if key=='模型训练':
    region=page.get_by_role('region',name='WorkBuddy 岗位对照')
    meter=region.get_by_role('progressbar')
    assert meter.get_attribute('value')=='5000' and meter.get_attribute('max')=='5500'
    bench_file.write_text(json.dumps(dict(bench_raw,model=50,done=1,keep=35,review=15)),encoding='utf8')
    page.locator('.bench-progress progress[value="5050"]').wait_for(timeout=8000)
    assert 'Hy4 实际返回 50' in region.inner_text()
    assert len(state()['jobs'])==8
   snap(key)
  print('PASS wide UI',errors,outsiders,overflows)
  assert not errors and not outsiders and not overflows
  return
 if extra:
  from extras import verify
  verify(page,extra.name,state,has,click,btn,nav,exact,snap)
  assert not outsiders and not errors and not overflows,(outsiders,errors,overflows)
  return
 click('运行筛选');click('模型检索')
 page.get_by_role('combobox',name='搜岗模型',exact=True).wait_for(timeout=2000)
 click('预览搜岗请求')
 has('发送内容')
 assert btn('确认发送本次请求').is_disabled()
 snap('search-consent');dismiss()
 assert not state().get('task') and not state()['runs']
 nav('消息中心');has('确认面试安排')
 snap('inbox')
 page.locator('.message-item').first.click()
 page.locator('.linked').first.click()
 has('岗位简介')
 snap('job')
 click('投递进度')
 snap('progress')
 nav('简历库')
 snap('library')
 page.locator('button.open-file').filter(has_text='示例简历').first.click()
 page.wait_for_function("()=>document.querySelector('canvas')?.width>450")
 snap('pdf')
 click('下一页');has('2 / 2 页')
 dismiss()
 nav('待我审核')
 snap('queue')
 page.locator('.record').filter(has_text='蓝景').click()
 click('审核材料')
 has('核对岗位条件')
 snap('verify')
 checks=page.locator('.review-grid input[type=checkbox]')
 checks.nth(0).check();checks.nth(1).check()
 click('保存核实结果')
 has('请先查看完整附件，多页 PDF 需逐页预览。')
 assert not btn('审核通过，暂不提交').is_enabled()
 click('下一页');has('2 / 2 页')
 page.wait_for_function("()=>document.querySelector('.review-grid input[type=checkbox]')?.disabled===false")
 checks.first.check()
 snap('review')
 click('审核通过，暂不提交');has('打开官网开始网申')
 snap('approved')
 assert sum(j['approved'] for j in state()['jobs'])==1 and len(state()['packets'])==4
 click('编辑投递内容')
 page.locator('dialog textarea').first.fill('本科，专业不限，接受应届，整理流程和反馈。')
 click('保存岗位');has('核对岗位条件')
 assert not any(j['approved'] for j in state()['jobs'])
 print('PASS 1 - roster, inbox, local two-page PDF, review, revocation',flush=True)
 nav('托管中心')
 snap('manager')
 exact('模型接入').click()
 click('其他兼容模型')
 page.get_by_placeholder('例如 本机模型').fill('样例模型')
 page.get_by_placeholder('https://服务商域名/v1').fill(origin+'/v1')
 page.get_by_placeholder('按服务商或本地模型名称准确填写').fill('demo')
 page.locator('input[type=password]').fill('qa-fake-token')
 page.get_by_role('checkbox',name='设为评估和改稿的默认模型').check()
 snap('provider')
 click('保存接入')
 click('测试已保存的连接')
 page.get_by_text('已收到模型测试回复',exact=False).first.wait_for()
 assert Local.calls==1
 nav('岗位库')
 page.locator('.record').filter(has_text='思远').click()
 click('请 样例模型 改稿')
 has('按岗位改写项目')
 click('预览实际请求')
 has('发送内容')
 assert btn('确认发送本次请求').is_disabled() and Local.calls==1
 snap('prompt')
 page.locator('dialog input[type=checkbox]').check()
 click('确认发送本次请求')
 has('原文与建议对照')
 assert Local.calls==2
 snap('suggest')
 click('在新稿中核对')
 page.wait_for_function("()=>document.querySelector('textarea.editor')?.value.includes('对照工单')")
 click('另存新版本')
 page.locator('.word-preview').wait_for()
 snap('word')
 assert len(state()['proposals'])==1 and state()['proposals'][0]['resolved'] is True
 assert not any(j['approved'] for j in state()['jobs'])
 nav('今日安排');click('运行筛选');click('在本机运行')
 has('本轮结果')
 snap('round')
 assert state()['runs'][0]['drafts']==1 and Local.calls==2
 dismiss()
 print('PASS 2 - alternate model, preview, compare, DOCX save, local screening',flush=True)
 # The provider accepts the request but sends no response. Local work must still be available.
 Local.hold.set()
 nav('岗位库')
 page.locator('.record').filter(has_text='思远').click()
 click('请 样例模型 改稿');click('预览实际请求')
 page.locator('dialog input[type=checkbox]').check()
 click('确认发送本次请求')
 btn('转到后台').wait_for(timeout=2000)
 assert Local.entered.wait(1)
 snap('model-wait')
 click('转到后台')
 nav('今日安排');click('运行筛选');click('在本机运行');has('本轮结果');dismiss()
 snap('background')
 page.reload()
 has('今天')
 page.locator('.task-strip').wait_for()
 click('停止任务')
 page.get_by_text('已停止',exact=False).first.wait_for(timeout=2000)
 Local.hold.clear();Local.release.set()
 nav('托管中心');exact('模型接入').click()
 click('测试已保存的连接')
 page.wait_for_function("()=>!document.querySelector('.task-strip')")
 assert Local.calls==4 and len(state()['proposals'])==1
 assert len(state()['packets'])==4
 print('PASS 4 - silent model, background navigation, local screening, stop, late answer, retry',flush=True)
 if os.environ.get('JOBDESK_QA_SLOW')=='1':
  Local.entered.clear();Local.release.clear();Local.hold.set()
  nav('岗位库');page.locator('.record').filter(has_text='思远').click()
  click('请 样例模型 改稿');click('预览实际请求')
  page.locator('dialog input[type=checkbox]').check()
  started=time.monotonic()
  click('确认发送本次请求')
  btn('转到后台').wait_for(timeout=2000)
  assert Local.entered.wait(1)
  page.locator('dialog').get_by_text('等待超时',exact=False).first.wait_for(timeout=68000)
  elapsed=time.monotonic()-started
  assert 59<elapsed<68,elapsed
  assert btn('确认发送本次请求').is_disabled()
  snap('timeout')
  dismiss()
  Local.hold.clear();Local.release.set()
  nav('今日安排');click('运行筛选');click('在本机运行');has('本轮结果');dismiss()
  assert len(state()['proposals'])==1 and len(state()['packets'])==4
  print(f'PASS 5 - automatic timeout after {elapsed:.1f}s, late result ignored, consent reset',flush=True)
 # A second model uses a separate key, even on the same server.
 nav('托管中心');exact('模型接入').click();click('新增模型')
 page.get_by_placeholder('例如 本机模型').fill('官网检索样例')
 page.get_by_placeholder('https://服务商域名/v1').fill(origin+'/v1')
 page.get_by_placeholder('按服务商或本地模型名称准确填写').fill('search-fixture')
 page.locator('input[type=password]').fill('second-token')
 page.get_by_role('checkbox',name='此接口已支持联网搜岗').check()
 assert not page.get_by_role('checkbox',name='设为评估和改稿的默认模型').is_checked()
 click('保存接入');btn('移除模型').wait_for()
 snap('multiple')
 d=state()
 assert len(d['providers'])==3 and d['provider']['model']=='demo'
 assert 'second-token' not in json.dumps(d) and 'qa-fake-token' not in json.dumps(d)
 key=next(row['id'] for row in d['providers'] if row['model']=='search-fixture')
 nav('今日安排');click('运行筛选');click('模型检索')
 chooser=page.get_by_role('combobox',name='搜岗模型',exact=True)
 assert chooser.input_value()=='codex'
 assert chooser.locator('option').filter(has_text='样例模型').is_disabled()
 chooser.select_option(value=key)
 snap('select-model')
 page.set_viewport_size(dict(width=830,height=570));snap('select-model-small')
 page.set_viewport_size(dict(width=1280,height=795))
 click('设为搜岗首选')
 btn('设为搜岗首选').wait_for(state='hidden')
 assert state()['search_profile']==key and state()['provider']['model']=='demo'
 dismiss();page.reload();has('今天')
 nav('岗位库');page.locator('.page-header').get_by_role('button',name='岗位搜索',exact=True).click();search_view('模型辅助');click('单次检索')
 assert chooser.input_value()==key
 before=Local.calls
 click('预览搜岗请求');has('发送内容')
 page.locator('dialog input[type=checkbox]').check()
 chooser.select_option(value='codex')
 click('预览搜岗请求');has('发送内容')
 assert btn('确认发送本次请求').is_disabled() and Local.calls==before
 chooser.select_option(value=key)
 click('预览搜岗请求');has('发送内容')
 assert btn('确认发送本次请求').is_disabled()
 page.locator('dialog input[type=checkbox]').check();click('确认发送本次请求');has('搜岗结果')
 assert Local.calls==before+1
 snap('model-result')
 d=state()
 assert '官网检索样例' in d['runs'][0]['text'] and d['runs'][0]['new']==1
 j=next(row for row in d['jobs'] if row['company']=='未央智造')
 assert not j['confirmed'] and not j['approved'] and not j['source_ok'] and j['doc']
 dismiss()
 print('PASS 6 - independent saved search choice, two keys, consent invalidation, model lead to draft',flush=True)
 nav('今日安排');click('运行筛选');click('粘贴岗位')
 page.wait_for_function('()=>document.querySelector(\'textarea[aria-label="搜岗要求"]\')?.value.includes("company")')
 raw=page.locator('dialog textarea:not([readonly])')
 item=dict(company='启明出行',title='汽车产品顾问',jd='接受应届毕业生，专业不限',source='https://example.org/jobs/102')
 raw.fill(json.dumps([dict(item,approved=True)]));click('检查岗位列表')
 page.locator('dialog .notice.warn').wait_for()
 raw.fill('```json\n'+json.dumps([item],ensure_ascii=False)+'\n```')
 snap('paste')
 click('检查岗位列表');btn('确认导入并筛选').wait_for()
 snap('paste-preview')
 assert not any(row['company']=='启明出行' for row in state()['jobs'])
 click('确认导入并筛选');has('导入结果');dismiss()
 assert state()['runs'][0]['new']==1 and Local.calls==before+1 and len(state()['packets'])==4
 nav('托管中心');exact('模型接入').click()
 page.get_by_role('combobox',name='选择已保存模型').select_option(value=key)
 click('移除模型');click('确认移除');btn('移除模型').wait_for(state='hidden')
 assert state()['search_profile']=='codex' and state()['provider']['model']=='demo'
 print('PASS 7 - manual handoff rejects extra fields, review/import, no request, remove profile',flush=True)
 nav('岗位库');click('添加岗位')
 f=page.locator('dialog input')
 f.nth(0).fill('测试科技');f.nth(1).fill('AI 支持')
 page.locator('dialog textarea').first.fill('面向2026届本科，要求三年经验及独立编程能力')
 snap('add')
 click('保存岗位');has('筛选拦截')
 assert state()['jobs'][-1]['check']['level']=='exclude'
 click('归档岗位')
 page.locator('dialog').get_by_role('button',name='归档岗位',exact=True).click()
 has('恢复岗位')
 nav('求职偏好')
 snap('prefs')
 page.locator('input[type=number]').last.fill('6000')
 click('保存并重新筛选')
 page.get_by_text('历史偏好版本 · 1').wait_for()
 assert state()['rules']['floor']==6000
 nav('数据安全');click('校验全部附件')
 page.get_by_text('份附件，内容摘要一致',exact=False).wait_for()
 activity=page.locator('.module-activity')
 activity.get_by_role('table',name='本次启动的任务统计').wait_for()
 assert activity.locator('tbody tr').count()==5
 activity.locator('.module-change').first.wait_for()
 click('刷新状态')
 activity.scroll_into_view_if_needed()
 snap('module-activity')
 btn('设置口令').scroll_into_view_if_needed()
 snap('security')
 click('设置口令')
 page.locator('dialog input').nth(0).fill('example-test')
 page.locator('dialog input').nth(1).fill('example-test')
 click('保存口令');click('立即锁定');has('求职工作台已锁定')
 assert state()=={'locked':True}
 snap('lock')
 page.locator('.gate input').fill('example-test');click('解锁');has('今天')
 for w,h in [(1024,670),(900,610),(830,570),(1536,900)]:
  page.set_viewport_size(dict(width=w,height=h))
  for t in ['今日安排','岗位库','托管中心','消息中心','数据安全','简历库','进度追踪']:
   nav(t);snap(str(w)+'-'+t)
  nav('岗位库');page.locator('.record').first.click();snap(str(w)+'-job')
  click('对应简历');snap(str(w)+'-resume')
 assert not outsiders and not errors,(outsiders,errors)
 assert len(state()['packets'])==4
 print('PASS 3 - add, exclude, archive, update preferences, check attachments, lock, unlock and layouts',flush=True)
 print('EXTERNAL_BROWSER_REQUESTS',outsiders,'OVERFLOW',overflows,'RUNTIME_ERRORS',errors,flush=True)
 assert not overflows
try:
 with sync_playwright() as pw:
  br=pw.chromium.launch(channel='msedge',headless=True,args=['--disable-background-networking','--disable-extensions'])
  pg=br.new_page(viewport=dict(width=1280,height=795),locale='zh-CN',service_workers='block')
  try:test(pg)
  except:
   pg.screenshot(path=str(out/'failure.png'))
   print('RUNTIME_ERRORS',errors,'OVERFLOW',overflows,flush=True)
   raise
  finally:br.close()
finally:
 proc.stdin.close();proc.wait(timeout=8)
 if extra:extra.cleanup()
 bench.cleanup()
 server.shutdown()
