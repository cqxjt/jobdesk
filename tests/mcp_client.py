"""Real stdio client + desktop pipe + Rust service. Only synthetic fixture data.
Requires the Python MCP SDK 1.x, jobdesk.exe and qa_bridge.exe in the release folder.
"""
import asyncio, base64, json, os, subprocess, tempfile
from pathlib import Path
from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

async def exercise(tmp,host,exe):
    def desktop(op,**fields):
        host.stdin.write(json.dumps(dict(op=op,**fields))+'\n')
        host.stdin.flush()
        return json.loads(host.stdout.readline())['ok']
    params=StdioServerParameters(command=str(exe),args=['--mcp'],env={'LOCALAPPDATA':tmp})
    async with stdio_client(params) as streams, ClientSession(*streams) as session:
        hello=await session.initialize()
        assert hello.serverInfo.name=='jobdesk'
        tools=(await session.list_tools()).tools
        assert len(tools)==14 and sum(bool(t.annotations.readOnlyHint) for t in tools)==6
        async def call(name,deny=False,**kwargs):
            r=await session.call_tool("jobdesk_"+name,kwargs)
            assert bool(r.isError)==deny, (name,r.content)
            text=r.content[0].text
            assert all(t not in text for t in ('person@example.org','测试同学','工单记录','模拟已投凭证','示例简历.pdf'))
            if not deny:return json.loads(text)
            return text
        msg=await call('summary',True)
        c=desktop('state')['mcp']['clients'][0]
        assert c['id'][:8] in msg and c['id'][:8] in hello.instructions
        def grant(level):desktop('mcp_grant',id=c['id'],access=level)
        grant('read')
        assert (await call('summary'))['confirmed']==4
        await call('preferences')
        assert (await call('list_jobs',query='智能'))['total']==2
        progress=await call('progress')
        assert progress['total']==4
        job=dict(company='测试企业',title='海外渠道支持',city='重庆',source='https://example.org/jobs/995',jd='大学本科，接受应届，专业不限。')
        await call('import_jobs',True,jobs=[job])
        grant('write')
        await call('import_jobs',True,jobs=[job|dict(approval='yes')])
        add=await call('import_jobs',jobs=[job])
        assert add['added']==1 and (await call('import_jobs',jobs=[job]))['duplicate']==1
        jid=add['jobs'][0]
        detail=await call('get_job',job=jid)
        assert not detail['source_verified']
        await call('add_evidence',job=jid,kind='media',topic='hiring',text='公布招聘计划二十人',url='https://example.org/news')
        await call('suggest_resume',job=jid,version=detail['version'],text='用真实项目说明需求梳理工作')
        reminder=dict(job=jid,title='查看笔试安排',due='2099-01-01 15:30')
        assert (await call('add_reminder',**reminder))['added']
        assert not (await call('add_reminder',**reminder))['added']
        after=desktop('state')
        assert len(after['jobs'])==9 and len(after['packets'])==4 and len(after['proposals'])==1
        assert not any(j['approved'] for j in after['jobs'])
        assert any(e['via']=='MCP 线索' for e in after['research'])
        assert len((await call('progress',job=jid))['jobs'][0]['reminders'])==1
        grant('revoke')
        await call('summary',True)
        print('PASS MCP',hello.protocolVersion,hello.serverInfo.version,'14 tools, connection codes, grants, privacy, import, evidence, draft, reminders, revoke; 4 packets unchanged')

async def main():
    release=Path(os.environ['CARGO_TARGET_DIR'])/'release'
    exe=Path(os.environ.get('JOBDESK_TEST_BINARY',str(release/'jobdesk.exe')))
    with tempfile.TemporaryDirectory() as tmp:
        host=subprocess.Popen([str(release/'examples'/'qa_bridge.exe')],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,encoding='utf8',env={**os.environ,'JOBDESK_QA_MCP_DIR':tmp})
        try:
            host.stdin.write(base64.b64encode(b'%PDF-1.4\n%%EOF\n').decode()+'\n')
            host.stdin.flush()
            assert host.stdout.readline().strip()=='READY'
            await asyncio.wait_for(exercise(tmp,host,exe),35)
        finally:
            host.stdin.close()
            host.wait(8)
if __name__=='__main__':asyncio.run(main())
