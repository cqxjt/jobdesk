"""Local operator controls. Never called from MCP or authorized by the remote model."""
import argparse,collections,hashlib,json,os,secrets,sys,time
from pathlib import Path
if __package__:
    from . import bridge
else:
    import bridge

def validate(d):
    meta=bridge.read(d/'manifest.json')
    packets=bridge.read(d/'packets.json')
    if meta['model']!='Hy4 flash' or meta['packets_sha256']!=hashlib.sha256((d/'packets.json').read_bytes()).hexdigest():raise ValueError('模型或试题摘要不符')
    base=[json.loads(r) for r in (d/'initial.jsonl').read_bytes().splitlines()]
    expected=[z['id'] for z in base]+[z['id'] for p in packets for z in p]
    if sorted(expected)!=list(range(1,meta['n']+1)) or len(base)!=meta['local'] or len(packets)!=meta['batches'] or len(expected)-len(base)!=meta['individual']:raise ValueError('快照编号缺失或重复')
    records=[]
    for idx,path in enumerate(sorted(d.glob('receipt-*.json')),1):
        if path.name!='receipt-%03d.json'%idx or idx>len(packets):raise ValueError('回执未连续')
        item=bridge.read(path)
        if item['batch']!=idx or [x['id'] for x in packets[idx-1]]!=[x['id'] for x in item['results']]:raise ValueError('回执与批次不符')
        for r in item['results']:
            if r['via']!='model' or r['batch']!=idx or bridge.CODES[r['code']]!=(r['decision'],r['reason']):raise ValueError('返回码和分类不符')
        records.append(item)
    return meta,base,records
def hold(d):
    p=d/'permit.json'
    if p.exists():
        p.replace(d/'paused-permit.json')
        bridge.log(d,'hold')

def select_regression(parent, target):
    if target.parent != parent.parent:
        raise ValueError('回归目录必须与已完成的快照同级')
    for folder in (parent, target):
        validate(folder)
    bridge.paired_snapshot(parent, target.name)
    bridge.verify_instructions(bridge.read(target/'manifest.json'))
    hold(target)
    selection = dict(name=target.name, binding=bridge.read(target/'snapshot-only.json'),
                     expires=time.time()+3600)
    path = bridge.selection_file(parent)
    bridge.write(path.parent, path.name, bridge.line(selection))
    bridge.log(target,'select_regression')

def clear_selection(parent):
    bridge.selection_file(parent).unlink(missing_ok=True)

def allow(d,observed):
    if observed!='Hy4 flash@0.00x':raise ValueError('需先核实当前模型及限免标记')
    meta,_,records=validate(d)
    bridge.verify_instructions(meta)
    if meta.get('regression'):
        if not isinstance(bridge.host_for(d, None), bridge.Snapshot):
            raise ValueError('回归评测仅允许已绑定的快照')
        bridge.Snapshot(d).coverage()
    i=len(records)+1
    if i>meta['batches']:raise ValueError('本次已完成')
    g=dict(model='Hy4 flash',multiplier='0.00x',through=i,key=secrets.token_hex(3),expires=time.time()+600)
    bridge.write(d,'permit.json',bridge.line(g))
    bridge.log(d,'operator_release',through=i,observation=observed)
    return i
def export(d,snapshot,target):
    if __package__:from . import report
    else:import report
    meta,base,records=validate(d)
    if meta.get('regression'):
        raise ValueError('回归评测请用 regression.py compare，不能覆盖基线')
    if hashlib.sha256((snapshot/'catalog.json').read_bytes()).hexdigest()!=meta['catalog_sha256']:raise ValueError('公开快照已变更')
    if hashlib.sha256((snapshot/'packets.json').read_bytes()).hexdigest()!=meta['packets_sha256']:raise ValueError('报告摘录与试题不一致')
    st=base+[z for group in records for z in group['results']]
    bridge.publish(d,st)
    bridge.write(snapshot,'results.jsonl',b''.join(bridge.line(z) for z in st))
    temp=target.with_name(target.stem+'.tmp.html')
    s=report.write_report(snapshot,temp)
    os.replace(temp,target)
    return {'total':meta['n'],'actual_model':s['model']['total'],'initial':s['local']['total'],'incomplete':s['pending']['total'],'prior':s['all']['prior'],'matrix':s['all']['matrix']}
def main():
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument('folder',type=Path)
    c=ap.add_subparsers(dest='op',required=True)
    c.add_parser('hold')
    c.add_parser('snapshot-only')
    c.add_parser('status')
    c.add_parser('select-regression').add_argument('target',type=Path)
    c.add_parser('clear-selection')
    c.add_parser('one').add_argument('--observed',required=True)
    out=c.add_parser('export')
    out.add_argument('snapshot',type=Path);out.add_argument('target',type=Path)
    a=ap.parse_args();d=a.folder
    if a.op=='hold':hold(d)
    if a.op=='select-regression':select_regression(d,a.target)
    if a.op=='clear-selection':clear_selection(d)
    if a.op=='snapshot-only':
        validate(d)
        hold(d)
        bridge.bind_snapshot(d)
    if a.op=='one':print('只开放一批',allow(d,a.observed))
    if a.op=='export':print(bridge.dump(export(d,a.snapshot,a.target)))
    if a.op=='status':
        meta,base,receipts=validate(d)
        print(bridge.dump(dict(total=meta['n'],local=len(base),batches=len(receipts),model_jobs=sum(len(r['results']) for r in receipts),needed=meta['individual'],last=receipts[-1]['time'] if receipts else None)))
if __name__=='__main__':main()
