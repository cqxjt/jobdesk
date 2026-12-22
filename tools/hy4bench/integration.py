"""End-to-end contract smoke test. All data and IPC addresses live in an ephemeral QA fixture."""
import base64, subprocess, sys, tempfile, os, json, hashlib, time, re
from pathlib import Path

def test(tmp, release):
    env={**os.environ,'JOBDESK_QA_MCP_DIR':str(tmp),'LOCALAPPDATA':str(tmp)}
    host=subprocess.Popen([str(release/'examples'/'qa_bridge.exe')],env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE)
    clients=[]
    def desktop(op,**args):
        host.stdin.write((json.dumps(dict(op=op,**args))+'\n').encode());host.stdin.flush()
        response=json.loads(host.stdout.readline())
        if 'error' in response:raise ValueError(response['error'])
        return response['ok']
    def session(cmd):
        client=subprocess.Popen(cmd,env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE)
        clients.append(client)
        def rpc(method,**params):
            msg=dict(jsonrpc='2.0',method=method,params=params)
            if method!='notifications/initialized':msg['id']=1
            client.stdin.write((json.dumps(msg)+'\n').encode());client.stdin.flush()
            if 'id' in msg:
                res=json.loads(client.stdout.readline())
                assert 'result' in res,res
                return res['result']
        rpc('initialize',protocolVersion='2025-11-25',clientInfo=dict(name='JobdeskQA',version='1'))
        rpc('notifications/initialized')
        rpc('tools/list')
        def call(name,deny=False,**kw):
            r=rpc('tools/call',name='jobdesk_'+name,arguments=kw)
            assert bool(r['isError'])==deny,r
            txt=r['content'][0]['text']
            assert 'person@example.org' not in txt and '测试同学' not in txt
            return txt
        return call
    try:
        host.stdin.write(base64.b64encode(b'%PDF-1.4\n%%EOF\n')+b'\n');host.stdin.flush()
        assert host.stdout.readline().strip()==b'READY'
        state=desktop('state')
        sources=state['scheduling']['sources'][:3]
        desktop('queue_start',sources=[v['id'] for v in sources],mode='full',drafts=False)
        cli=session([str(release/'jobdesk.exe'),'--mcp'])
        pending=desktop('state')['mcp']['clients']
        assert len(pending)==1 and pending[0]['name']=='JobdeskQA'
        desktop('mcp_grant',id=pending[0]['id'],access='write')
        for n in (1103,2054,2798):
            t=json.loads(cli('claim_task'))
            cli('report_task',task=t['task'],lease=t['lease'],url=t['url'],status='completed',note='仅用于模拟测试，未在公网请求任何信息',end_proof='离线模拟清单已到末页',coverage=dict(scope='合成数据',checked=n,total=n,cursor=''))
        assert json.loads(cli('queue_status'))['closed']
        desktop('mcp_grant',id=pending[0]['id'],access='revoke')
        d=tmp/'JobdeskBench'/'test'
        d.mkdir(parents=True)
        def write(f,obj):
            (d/f).write_text(json.dumps(obj)+'\n',encoding='utf8')
        write('packets.json',[[{'id':2,'prompt':'合成岗位 专业不限'}]])
        write('initial.jsonl',dict(id=1,decision='intern',reason='合成',via='local'))
        write('manifest.json',dict(model='Hy4 flash',packets_sha256=hashlib.sha256((d/'packets.json').read_bytes()).hexdigest(),n=2,local=1,individual=1,batches=1))
        bench=session([sys.executable,'-I','-B','-u',str(Path(__file__).with_name('bridge.py')),str(d),str(release/'jobdesk.exe')])
        read_only=desktop('state')['mcp']['clients']
        for _ in range(40):
            if read_only:break
            time.sleep(.05)
            read_only=desktop('state')['mcp']['clients']
        assert len(read_only)==1 and read_only[0]['name']=='WorkBuddy-Hy4-Jobdesk'
        desktop('mcp_grant',id=read_only[0]['id'],access='read')
        assert json.loads(bench('coverage'))['desktop']['checked']==5955
        bench('replay',deny=True)
        write('permit.json',dict(model='Hy4 flash',multiplier='0.00x',through=1,key='fixture',expires=time.time()+60))
        ask=bench('replay')
        assert '合成岗位' in ask
        ticket=re.search('ticket=([a-z0-9]+)',ask)[1]
        bench('vote',ticket=ticket,codes='A:K')
        assert json.loads((d.parent/'status.json').read_bytes())['model']==1
        bench('preferences',deny=True)
        bench('import_jobs',deny=True)
        assert len(desktop('state')['packets'])==len(state['packets'])
        assert len(desktop('state')['jobs'])==len(state['jobs'])
        print('PASS: QA-only app + stdio gateway + public query + synthetic vote + status + formal jobs unchanged')
    finally:
        for client in clients:client.stdin.close();client.wait(5)
        host.stdin.close();host.wait(8)
if __name__=='__main__':
    with tempfile.TemporaryDirectory() as tmp:
        test(Path(tmp),Path(os.environ['CARGO_TARGET_DIR'])/'release')
