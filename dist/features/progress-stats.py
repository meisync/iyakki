#!/usr/bin/env python3
"""progress-stats.py [--gap]   Impl and Test averages of FEATURES.md (live rows: not deprecated), overall and per area; --gap lists the rows whose Impl is under 100
as TSV (id, status, impl, test, feature) for planning lanes. The numbers the owner's targets are measured with (docs/development/SUNDAY-TARGETS-2026-12-06.md)."""
import re, sys, collections, os
root = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..')
rows = []
for l in open(os.path.join(root, 'FEATURES.md')):
    if not l.startswith('| F-'):
        continue
    c = [x.strip() for x in l.split('|')[1:-1]]
    if len(c) < 9:
        continue
    m = re.match(r'(\d+)/(\d+)', c[5])
    if m and c[3] != 'deprecated':
        rows.append((c[0], c[3], int(m.group(1)), int(m.group(2)), c[1]))
# parked rows (docs/development/parked-rows.txt, owner 2026-12-05) are left out of every percentage; PARKED=0 in the environment counts them again
parked = set()
if os.environ.get('PARKED', '1') != '0':
    pf = os.path.join(root, 'docs', 'development', 'parked-rows.txt')
    if os.path.exists(pf):
        parked = {x.strip() for x in open(pf) if x.strip() and not x.startswith('#')}
n_parked = sum(1 for r in rows if r[0] in parked)
rows = [r for r in rows if r[0] not in parked]

def line(name, rs):
    n = len(rs)
    i = sum(r[2] for r in rs) / n
    t = sum(r[3] for r in rs) / n
    return f"{name:10s} rows {n:5d}  Impl {i:5.1f}%  Test {t:5.1f}%  Impl<100 {sum(r[2] < 100 for r in rs):4d}  Test<100 {sum(r[3] < 100 for r in rs):4d}  Test>=70 {sum(r[3] >= 70 for r in rs):4d}"

if '--gap' in sys.argv:
    for r in rows:
        if r[2] < 100:
            print('\t'.join([r[0], r[1], str(r[2]), str(r[3]), re.sub(r'[`*|]', '', r[4])[:140]]))
    sys.exit(0)
print(f"(parked rows left out of the percentages: {n_parked}; PARKED=0 counts them)")
print(line('ALL', rows))
area = collections.defaultdict(list)
for r in rows:
    area[r[0].split('-')[1]].append(r)
for a, rs in sorted(area.items(), key=lambda kv: -len(kv[1]))[:int(os.environ.get('AREAS', '10'))]:
    print(line(a, rs))
print(line('CORE+SDK', area['CORE'] + area['SDK']))
# the owner's groups (2026-12-01): CORE; SDK building blocks; APPS = rows of the form "<APP> on the (UI) SDK" or "The full <APP> screen as/on ..."
def group(r):
    a = r[0].split('-')[1]
    t = re.sub(r'[`*]', '', r[4])
    if a == 'CORE':
        return 'CORE'
    if a == 'SDK':
        return 'APPS' if (re.match(r'^[A-Z][A-Z0-9 /&-]{2,} on the (UI )?SDK', t) or re.match(r'^The full [A-Z ]+ (screen )?(as|on)', t)) else 'SDK'
    return 'OTHER'
grp = collections.defaultdict(list)
for r in rows:
    grp[group(r)].append(r)
for k in ('CORE', 'SDK', 'APPS', 'OTHER'):
    if grp[k]:
        print(line(k, grp[k]))
short = sum(100 - r[2] for r in rows) / 100
print(f"Impl shortfall {short:.1f} row-equivalents (96% allows {0.04 * len(rows):.1f}; 99.7% allows {0.003 * len(rows):.1f})")

# the owner's targets: Test SDK 75 (was 80 until 2026-12-20), CORE 85, APPS 85, all by 2026-12-20 23:59 (docs/development/TARGET-2026-12-20.md); the gap is in Test points
# (one row going 50 -> 70 is 20 points, 70 -> 100 is 30)
TARGETS = {'SDK': 75.0, 'CORE': 85.0, 'APPS': 85.0}
print("Targets by 2026-12-20 23:59:")
for k, goal in TARGETS.items():
    rs = grp[k]
    if not rs:
        continue
    cur = sum(r[3] for r in rs) / len(rs)
    need = max(0.0, (goal - cur) * len(rs))
    print(f"  {k:5s} Test {cur:5.1f}% of {goal:.0f}%  {'MET' if cur >= goal else f'short {goal - cur:4.1f} pts = {need:6.0f} row-points (= {need / 20:5.0f} rows 50->70 or {need / 30:5.0f} rows 70->100)'}")
