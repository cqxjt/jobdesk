"""A client paired from the real React window, with temporary QA backend only."""
from pathlib import Path
import subprocess,os,json
def verify(page,env,state,has,click,btn,nav,exact,snap):
    nav('托管中心');exact('MCP 接入').click()
    has('新连接会在这里等你授权')
    config=json.loads(page.locator('textarea[aria-label="本机 MCP 配置"]').input_value())
    assert config['mcpServers']['jobdesk']['args']==['--mcp']
    snap('mcp')
    proc=subprocess.Popen([str(Path(os.environ['CARGO_TARGET_DIR'])/'release/jobdesk.exe'),'--mcp'],env={**os.environ,'LOCALAPPDATA':env},stdin=subprocess.PIPE,stdout=subprocess.PIPE,encoding='utf8',text=True)
    def request(method,data):
        packet=dict(jsonrpc='2.0',method=method,params=data)
        if method!='notifications/initialized':packet['id']=8
        proc.stdin.write(json.dumps(packet)+'\n');proc.stdin.flush()
        if 'id' in packet:
            reply=json.loads(proc.stdout.readline())
            assert reply['id']==8
            return reply
    def call(tool,**kwargs):return request('tools/call',{'name':'jobdesk_'+tool,'arguments':kwargs})['result']
    try:
        hello=request('initialize',{'protocolVersion':'2025-06-18','capabilities':{},'clientInfo':{'name':'Sample Client','version':'1'}})
        assert hello['result']['protocolVersion']=='2025-06-18'
        request('notifications/initialized',{})
        assert request('tools/call',{'name':'dispatch','arguments':{}})['error']['code']==-32602
        has('待你授权')
        code=page.locator('.mcp-client code').inner_text()
        assert code in hello['result']['instructions']
        snap('mcp-pending')
        click('仅查询')
        page.get_by_text('仅查询',exact=True).first.wait_for()
        assert not call('summary')['isError']
        rows=[dict(company='嘉树智造',title='海外渠道专员',city='厦门',jd='经验不限，专业不限。',source='https://example.org/jobs/358')]
        assert call('import_jobs',jobs=rows)['isError']
        click('允许协作')
        page.wait_for_function("()=>Array.from(document.querySelectorAll('.mcp-client button')).some(x=>x.disabled && x.textContent.includes('允许协作'))")
        page.set_viewport_size(dict(width=830,height=570));snap('mcp-830')
        nav('岗位库')
        assert not call('import_jobs',jobs=rows)['isError']
        page.locator('.record').filter(has_text='嘉树').first.wait_for(timeout=6000)
        assert len(state()['jobs'])==9
        nav('托管中心'); exact('MCP 接入').click();click('撤销授权')
        has('新连接会在这里等你授权')
        assert call('summary')['isError']
    finally:
        proc.stdin.close();proc.wait(10)
    page.set_viewport_size(dict(width=1280,height=795))
    nav('岗位搜索');click('企业与来源');click('订阅来源')
    freq=page.get_by_role('combobox',name='定时搜岗频率')
    assert freq.is_disabled()
    page.get_by_placeholder('企业招聘站名称').fill('测试来源')
    page.get_by_placeholder('https://',exact=True).first.fill('https://example.org/jobs/')
    click('添加来源')
    page.wait_for_function("()=>!document.querySelector('[aria-label=定时搜岗频率]')?.disabled")
    freq.select_option(value='60')
    has('停止定时搜岗')
    snap('feeds-active')
    nav('岗位库');nav('岗位搜索');click('企业与来源');click('订阅来源');has('停止定时搜岗')
    click('暂停')
    page.wait_for_function("()=>document.querySelector('[aria-label=定时搜岗频率]')?.disabled")
    assert freq.input_value()=='0'
    assert not state().get('task') and len(state()['packets'])==4
    print('PASS MCP request, approval, downgrade/revocation, cross-process refresh and feed schedule isolation',flush=True)
