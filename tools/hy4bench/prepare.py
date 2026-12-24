"""Jobdesk offline replay. Remove answer keys before filtering or MCP access."""
import argparse, hashlib, json, os, re, subprocess, collections
from pathlib import Path
if __package__:
    from .bridge import benchmark_settings, instructions_digest
    from .data import clean
else:
    from bridge import benchmark_settings, instructions_digest
    from data import clean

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
def compact(value):
    """Keep clause boundaries and English spaces, one numbered job per line."""
    return ' ｜ '.join(' '.join(s.split()) for s in clean(value).splitlines() if s.strip())


def extract(x):
    # A preference at the end of a clause can qualify just one of several
    # requirements. Never relocate it, drop the duties or cut a sentence.
    return compact(x['jd'])


def prompt_for(x):
    fields = [compact(x[k]) for k in ('company', 'title', 'city', 'batch')]
    return ' · '.join(fields) + ' 【正文】' + extract(x)


def pack(items, batch=48, limit=9000):
    """Bound both the job count and the body size, including 'A1 ' and LF."""
    if not 1 <= batch <= 26 * 6:
        raise ValueError('每批需为 1 到 156 岗')
    packets = []
    used = 0
    for item in items:
        size = len(item['prompt']) + 4
        if size > limit:
            raise ValueError(f"岗位 {item['id']} 超过单批上限，需单独复核原文")
        if not packets or len(packets[-1]) >= batch or used + size > limit:
            packets.append([])
            used = 0
        packets[-1].append(item)
        used += size
    return packets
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
    packets=pack(model,batch)
    print('local',collections.Counter(z['decision'] for z in decisions),'for Hy4',len(model),'batches',len(packets),'chars',sum(len(x['prompt']) for x in model))
    if any(folder.glob('receipt-*.json')) or (folder/'results.jsonl').exists() or (folder/'packets.json').exists():raise RuntimeError('Existing replay. Use a new run directory.')
    write(folder/'packets.json',js(packets))
    write(folder/'initial.jsonl',''.join(js(d)+'\n' for d in decisions))
    write(folder/'results.jsonl',(folder/'initial.jsonl').read_text('utf8'))
    write(folder/'manifest.json',js({'protocol':2,'model':'Hy4 flash',
        'instructions_sha256':instructions_digest(),
        'catalog_sha256':hashlib.sha256((folder/'catalog.json').read_bytes()).hexdigest(),
        'packets_sha256':hashlib.sha256((folder/'packets.json').read_bytes()).hexdigest(),
        'n':len(rows),'local':len(decisions),'individual':len(model),'batches':len(packets)}))
if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('folder',type=Path);p.add_argument('exe',type=Path);p.add_argument('--batch',type=int,default=48)
    a=p.parse_args();main(a.folder,a.exe,a.batch)
