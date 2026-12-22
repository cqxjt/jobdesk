"""Stage public vacancies only. No queries, model calls or access to private application data."""
from pathlib import Path
from urllib.parse import urlsplit,parse_qsl
import argparse, hashlib, json, os, re, sys, tempfile

allowed=dict(company=120,title=160,city=350,source=2500,jd=18000,
             pay=350,notes=4000,batch=350,source_date=350)
limit=1048576

def prepare(raw):
    if not 0<len(raw)<=limit:raise ValueError('文件为空或过大')
    data=json.loads(raw.decode('utf-8-sig'))
    if not isinstance(data,list) or not 1<=len(data)<=40:raise ValueError('需要含 1 至 40 条岗位的数组')
    for n,d in enumerate(data,1):
        if not isinstance(d,dict) or set(d)-set(allowed):raise ValueError(f'第 {n} 项字段不符合约定')
        if not all(isinstance(t,str) and not re.search(r'[@\x00]|(?<!\d)1[3-9][0-9]{9}(?!\d)',t if k!='source' else '') and len(t)<=allowed[k] for k,t in d.items()):
            raise ValueError(f'第 {n} 项请检查文本、长度以及联系方式')
        if not all(d.get(k,'').strip() for k in ('company','title','source','jd')) or len(d['jd'].strip())<4:
            raise ValueError(f'第 {n} 项缺少必要内容')
        url=d['source'].strip()
        u=urlsplit(url)
        keys={k.lower() for k,_ in parse_qsl(u.query,keep_blank_values=True)}
        if (u.scheme!='https' or u.port not in (None,443) or not u.hostname or '.' not in u.hostname or u.username or u.password
            or u.hostname.endswith(('.local','.internal','.localhost')) or re.fullmatch(r'[0-9.]+',u.hostname)
            or re.search(r'[@\x00-\x20\\"]|(?:sessionid|password|api_key|token)=',url,re.I)
            or keys.intersection({'token','session','auth','password','access_token','id_token','api_key','authorization','ticket','secret','sid'})):
            raise ValueError(f'第 {n} 项请使用不带账号或令牌的公开 HTTPS 岗位链接')
    b=json.dumps(data,sort_keys=True,ensure_ascii=False,separators=(',',':')).encode()
    if len(b)>limit:raise ValueError('文件超过 1 MB')
    return len(data),b

def save(b):
    if os.name!='nt' or not os.environ.get('LOCALAPPDATA'):raise ValueError('请在当前 Windows 工作台账户中运行')
    root=Path(os.environ['LOCALAPPDATA'])/'local.jobdesk.workbench'
    folder=root/'leads'
    for d in [root,folder]:
        d.mkdir(exist_ok=True)
        if not d.is_dir() or d.lstat().st_file_attributes & 0x400:raise ValueError('目标目录不可用')
    dest=folder/('jobs-'+hashlib.sha256(b).hexdigest()+'.json')
    if dest.exists():return '已有相同批次'
    with tempfile.NamedTemporaryFile(dir=folder,delete=False,suffix='.writing') as tmp:
        tmp.write(b)
    p=Path(tmp.name)
    try:p.rename(dest)
    except FileExistsError:return '已有相同批次'
    finally:p.unlink(missing_ok=True)
    return '已交给待导入目录'

def main():
    p=argparse.ArgumentParser()
    mode=p.add_mutually_exclusive_group(required=True)
    mode.add_argument('--check',action='store_true')
    mode.add_argument('--stage',action='store_true')
    p.add_argument('file',nargs='?')
    args=p.parse_args()
    if args.file:
        with open(args.file,'rb') as src:raw=src.read(limit+1)
    else:raw=sys.stdin.buffer.read(limit+1)
    n,b=prepare(raw)
    print(('校验通过' if args.check else save(b))+f'，{n} 条公开岗位。未发起投递。')
if __name__=='__main__':
    try:main()
    except (ValueError,UnicodeError,OSError) as e:
        sys.exit('未写入。'+str(e))
