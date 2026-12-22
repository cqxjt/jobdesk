"""Jobdesk offline replay. Remove answer keys before filtering or MCP access."""
import argparse, hashlib, json, os, re, subprocess, collections
from pathlib import Path
if __package__:
    from .bridge import benchmark_settings
else:
    from bridge import benchmark_settings

def local_rules():
    return benchmark_settings()['rules']
def write(path, value):
    tmp=path.with_suffix('.part')
    tmp.write_text(value,encoding='utf8')
    os.replace(tmp,path)
def js(obj):
    return json.dumps(obj,ensure_ascii=False,separators=(',',':'))
def plain(row):
    return {key:row[key] for key in ('id','title','company','city','batch','jd')}
def read_rules(rows,exe):
    raw=('\n'.join([js(local_rules())]+[js(x | {'id':str(x['id'])}) for x in rows])+'\n').encode()
    res=subprocess.run([str(exe)],input=raw,capture_output=True,timeout=100,check=True)
    answers=[json.loads(x) for x in res.stdout.splitlines()]
    if len(rows)!=len(answers): raise ValueError('incomplete preflight')
    return answers
def req(jd):
    return re.split(r'任职(?:资格|要求)|岗位要求|职位要求|Who We Look For|What We.re Looking For|基本要求|任职条件',jd,flags=re.I)[-1].lstrip('：: \n\t')
def gate(x,screen):
    t,j,b=x['title'],x['jd'],x['batch']
    if '实习' in b:return 'intern','招聘方列为实习'
    if re.search(r'入职前.{0,10}(?:缴纳|支付).{0,5}(押金|学费)|办理培训贷|先交押金|扣押身份证原件',j):return 'review','风险隔离，暂停进一步处理'
    h=screen['hard']
    r=req(j)
    if len(r.strip('/—- .\r\n\t：'))<6:return 'missing','任职要求过短或空缺'
    if h and not re.search('不要求会写代码|无需编程|不要求编程|可接受无经验|无经验亦可',j):return 'reject','、'.join(h[:3])
    q=re.sub(r'\s','',r)
    if re.search(r'2027届(?:全日制|本科|硕士|应届|大学|毕业)',q) and not re.search(r'2026|26届|往届|毕业.{0,4}年以?内|优先考虑2027',q):return 'reject','正文列出 2027 届，未载明往届适用'
    if re.search(r'持有C1|C1及以上|C1驾驶证|C1驾照',q,re.I) and not re.search('C2|C1.{0,6}优先',q,re.I):return 'reject','明示需要 C1 驾照'
    if re.search(r'本科及以上学历在校生|本科或硕士在读|限在校生',q):return 'reject','要求在读身份'
    yr=re.search(r'(?<!\d)([1-9]\d?(?:[-–~至][1-9]\d?)?年(?:及?以上|左右)?)(?!内|以?下)[^；。！？\n]{0,37}?(?:工作经验|经验|经历)',q)
    if yr and not re.search(r'不限经验|接受应届|无需经验|应届生亦可|毕业生可|优先|更佳|为佳|可放宽|加分|应届可|毕业.{0,4}年以?内',q[max(yr.start()-15,0):yr.end()+24]):
        return 'reject','正文列出相关经验要求 '+yr.group(1)
    if re.search(r'(?:minimum(?: of)?|at least|more than|over|a minimum of)\s+[1-9]\d*\+?\s*years?|(?<!\d)[1-9]\d*\+\s*years?\s+(?:of\s+)?(?:experience|work|in\b)',r,re.I) and not re.search('preferred|plus|new graduate|no experience',r,re.I):return 'reject','任职条件含最低经验年限'
    if re.search(r'(?i)fluency in English|fluent in (?:both )?English|Fluent in Korean|英语听说读写优秀|英语、粤语、普通话均可作为工作语言',r) and not re.search('优先|加分|preferred|a plus',r,re.I):return 'reject','工作语言要求需流利沟通'
    return None
def short(s,n):
    return re.sub(r'[\s|\x00-\x1f]+','',s).replace(chr(96),'')[:n]
def extract(x):
    q=req(x['jd'])
    chunks=[p.strip(' \t、.-)') for p in re.split('[。\n；;]',q) if len(p.strip())>4] or [q]
    def order(k):
        return (sum(bool(re.search(p,chunks[k],re.I))*score for p,score in [
          (r'专业|本科|硕士|博士|院校|学位|学历|在校|应届|毕业|届|degree|graduate',5),
          (r'优先|不要求|不限|经验|实习|加分',2),
          (r'编程|代码|软件开发|Python|SQL|C\+\+|JAVA\b|years?|英语|英文|fluent|experience|驾驶|[1-9]\s*年',6),
          (r'Codex|Vibe\s*Coding|AI\s*Coding|20[2-3]\d.{0,8}届|毕业.{0,4}年以?内',10),
          (r'用户|模型|智能体|机器人|AI|业务|方案|销售',1)]),-k)
    a=sorted(range(len(chunks)),key=order,reverse=True)[:2]
    def phrase(raw):
        q=short(raw,200)
        if len(q)<=64:return q
        m=re.search('非必需|优先|更佳|加分|不限|无需|亦可|不要求|可放宽',q[41:])
        return q[:41]+('…'+m[0] if m else '…')
    first=re.findall(r'官网(?:学历要求|工作年限)：([^。\n]{1,30})',x['jd'][:110])
    return (' '.join(first)+' ' if first else '')+' / '.join(phrase(chunks[k]) for k in sorted(a))
def prompt_for(x):
    return ' '.join([short(x['company'],9),short(x['title'],40),short(x['city'],32),short(x['batch'],42),extract(x)])
def main(folder,exe,batch):
    data=json.loads((folder/'catalog.json').read_text('utf8'))
    if len(data)!=5955 or sorted(x['id'] for x in data)!=list(range(1,5956)):raise ValueError('catalog')
    rows=[plain(x) for x in data]
    decisions=[]; model=[]
    for x,s in zip(rows,read_rules(rows,exe)):
        verdict=gate(x,s)
        if verdict:
            decisions.append(dict(id=x['id'],decision=verdict[0],reason=verdict[1],via='local'))
            continue
        model.append({'id':x['id'],'prompt':prompt_for(x)})
    model.sort(key=lambda x:hashlib.sha256(('hy4-replay-1:'+str(x['id'])).encode()).digest())
    packets=[]
    for item in model:
        if not packets or len(packets[-1])>=batch: packets.append([])
        packets[-1].append(item)
    print('local',collections.Counter(z['decision'] for z in decisions),'for Hy4',len(model),'batches',len(packets),'chars',sum(len(x['prompt']) for x in model))
    if any(folder.glob('receipt-*.json')) or (folder/'results.jsonl').exists() or (folder/'packets.json').exists():raise RuntimeError('Existing replay. Use a new run directory.')
    write(folder/'packets.json',js(packets))
    write(folder/'initial.jsonl',''.join(js(d)+'\n' for d in decisions))
    write(folder/'results.jsonl',(folder/'initial.jsonl').read_text('utf8'))
    write(folder/'manifest.json',js({'protocol':1,'model':'Hy4 flash','catalog_sha256':hashlib.sha256((folder/'catalog.json').read_bytes()).hexdigest(),'packets_sha256':hashlib.sha256((folder/'packets.json').read_bytes()).hexdigest(),'n':len(rows),'local':len(decisions),'individual':len(model),'batches':len(packets)}))
if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('folder',type=Path);p.add_argument('exe',type=Path);p.add_argument('--batch',type=int,default=48)
    a=p.parse_args();main(a.folder,a.exe,a.batch)
