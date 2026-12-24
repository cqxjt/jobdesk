"""Paired, blind replay of every reviewed model case in a completed snapshot."""
import argparse
import hashlib
from pathlib import Path

if __package__:
    from . import bridge, prepare, report, runbook
else:
    import bridge, prepare, report, runbook


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def reference(folder):
    """Return frozen local evidence in stable order independent of old decisions."""
    files = ('catalog.json', 'packets.json', 'manual.json', 'results.jsonl', 'manifest.json')
    hashes = {name: digest(folder / name) for name in files}
    meta = bridge.read(folder / 'manifest.json')
    if any(meta[key + '_sha256'] != hashes[key + '.json'] for key in ('catalog', 'packets')):
        raise ValueError('历史快照与清单不符')
    data = report.load(folder)
    if data['repeats'] or data['stats']['pending']['total']:
        raise ValueError('基线含重复结果或缺少回执')
    selected = [r for r in data['rows'] if r['manual'] and r['via'] == 'model']
    if not selected or any(not r['packet'] for r in selected):
        raise ValueError('无已复核的模型样本或缺少旧输入')
    selected.sort(key=lambda r: hashlib.sha256(f"paired-1:{r['id']}".encode()).digest())
    return selected, hashes


def cohort(baseline, audit_of):
    rows, hashes = reference(baseline)
    if audit_of is None:
        return rows, hashes
    # Take every first-pass rejection, regardless of the reference label.
    first = compare(baseline, audit_of)
    rejected = {r['id'] for r in first['rows'] if r['after'] == 'reject'}
    if not rejected:
        raise ValueError('本轮没有排除项需要复查')
    files = [audit_of/'manifest.json', *sorted(audit_of.glob('receipt-*.json'))]
    hashes['first_pass'] = hashlib.sha256(b''.join(p.read_bytes() for p in files)).hexdigest()
    subset = [r for r in rows if r['id'] in rejected]
    subset.sort(key=lambda r: hashlib.sha256(f"audit-1:{r['id']}".encode()).digest())
    return subset, hashes


def build(baseline, run, audit_of=None):
    rows, hashes = cohort(baseline, audit_of)
    # Dense numbers refer to positions in the frozen permutation. No original
    # ids, prior classifications, review notes or links in the MCP directory.
    items = [dict(id=i, prompt=prepare.prompt_for(prepare.plain(row)))
             for i, row in enumerate(rows, 1)]
    packets = prepare.pack(items)
    body = bridge.dump(packets).encode()
    meta = dict(protocol=2, regression=True, model='Hy4 flash', n=len(rows),
                local=0, individual=len(rows), batches=len(packets), reference=hashes,
                audit=audit_of is not None,
                instructions_sha256=bridge.instructions_digest(audit_of is not None),
                packets_sha256=hashlib.sha256(body).hexdigest())
    run.mkdir(parents=True, exist_ok=False)
    bridge.write(run, 'manifest.json', bridge.line(meta))
    bridge.write(run, 'packets.json', body)
    bridge.write(run, 'initial.jsonl', b'')
    runbook.validate(run)
    bridge.bind_snapshot(run)
    return [len(group) for group in packets]


def compare(baseline, run, audit_of=None):
    rows, hashes = cohort(baseline, audit_of)
    bridge.Snapshot(run).coverage()
    meta, local, receipts = runbook.validate(run)
    if (not meta.get('regression') or meta['reference'] != hashes or local
            or meta.get('audit', False) != (audit_of is not None) or len(rows) != meta['n']):
        raise ValueError('参考快照或复核基准有变')
    if len(receipts) != meta['batches']:
        raise ValueError('批次不完整，暂不计分')
    packets = bridge.read(run / 'packets.json')
    pairs = []
    for group, rec in zip(packets, receipts, strict=True):
        for item, result in zip(group, rec['results'], strict=True):
            job = rows[item['id'] - 1]
            if item['prompt'] != prepare.prompt_for(prepare.plain(job)):
                raise ValueError('试题与原文映射不一致')
            before, after, target = job['decision'], result['decision'], job['manual']['advice']
            if audit_of is not None:
                before = 'reject'
                # A disagreement can only trigger a review, never auto-accept.
                if after != 'reject':
                    after = 'review'
            pairs.append(dict(id=job['id'], before=before, after=after, target=target,
                              batch=rec['batch'], code=result['code'], reason=result['reason'],
                              old_prompt=job['packet']['prompt'], prompt=item['prompt']))
            if audit_of is not None:
                pairs[-1].update(audit_vote=result['decision'], old_prompt=item['prompt'])
    old = {x['id'] for x in pairs if x['before'] != x['target']}
    new = {x['id'] for x in pairs if x['after'] != x['target']}
    stats = dict(total=len(pairs), fixed=len(old-new), regressed=len(new-old),
                 old_errors=len(old), new_errors=len(new))
    return dict(stats=stats, rows=sorted(pairs, key=lambda x: x['id']))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=['prepare', 'compare'])
    parser.add_argument('baseline', type=Path)
    parser.add_argument('run', type=Path)
    parser.add_argument('--audit-of', type=Path, help='对已完成回归的全部排除项做独立核验')
    args = parser.parse_args()
    if args.action == 'prepare':
        print(bridge.dump({'batches': build(args.baseline, args.run, args.audit_of)}))
    else:
        print(bridge.dump(compare(args.baseline, args.run, args.audit_of)['stats']))


if __name__ == '__main__':
    main()
