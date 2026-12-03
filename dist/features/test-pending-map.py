import re,os,collections,datetime
scn={f.rsplit('.',1)[0] for f in os.listdir('dist/autotest/scenarios')}
rows=[]
for l in open('FEATURES.md'):
    if not l.startswith('| F-'): continue
    c=[x.strip() for x in l.strip().strip('|').split('|')]
    if len(c)<9 or c[3]=='deprecated': continue
    m=re.match(r'(\d+)/(\d+)',c[5])
    if not m: continue
    rows.append(dict(id=c[0],st=c[3],i=int(m.group(1)),t=int(m.group(2)),man=c[6],feat=c[1],notes=c[8]))
def area(r): return re.match(r'F-([A-Z0-9]+)',r['id']).group(1)
HW=re.compile(r'real (microphone|hardware|board|machine|sound card|device)|on a real|owner.s .* board|first boot on|Raspberry Pi|KV260|T2 |MacBook|Bluetooth|Windows and macOS|Windows \(|USB writer|Secure Boot|BIOS|4Kn|touch screens?|Alexa|wake phrase|Gemini voice|aarch64|Asahi|Apple Silicon|real mic|speaker',re.I)
SVC=re.compile(r'live verification|OpenAI|Claude|Gemini|cloud tenant|k3s|yt-dlp|WebRTC|H\.264',re.I)
low=[r for r in rows if r['t']<50]
cat=collections.defaultdict(list)
for r in low:
    txt=r['feat']+' '+r['notes'][:200]
    if r['st']=='planned': cat['A. Planned: nothing built yet'].append(r)
    elif r['t']==0 and re.search(r'visible part',r['feat']): cat['B. Visible-part sub-rows: a QEMU scenario can prove the page (scenario exists or is written, not yet run twice)'].append(r)
    elif HW.search(txt): cat['C. Needs real hardware or a person at a machine (a fake cannot reach 50)'].append(r)
    elif SVC.search(txt): cat['D. Needs a real service, engine build or cluster'].append(r)
    else: cat['E. Fakes-only tests may reach 50: tests exist but are not mapped or do not cover the whole row (candidates for the mapping pass)'].append(r)
r50=[r for r in rows if r['t']==50]
back=[r for r in r50 if r['man']=='none' and r['id'] not in scn]
withscn=[r for r in r50 if r['id'] in scn]
hum=[r for r in r50 if r['man'].startswith('needed')]
r70=[r for r in rows if r['t']==70]
out=[]
w=out.append
w('# Where the Test column stands and what blocks each rung')
w('')
w('**For:** the owner and the lanes that write tests. **You will get:** the counts per rung, the rows below 50 sorted by what blocks them, and the backlog for the rungs above.  Written %s from FEATURES.md (the numbers change when the matrix does; regenerate with `python3 dist/features/test-pending-map.py`).'%datetime.date.today())
w('')
w('## The rungs (from the iyakki-feature-rows rules)')
w('')
w('| Test | What it means | Rows now |')
w('|---|---|---|')
n=collections.Counter(r['t'] for r in rows)
w('| 0 | nothing run | %d |'%n[0])
w('| 30 | parts or fakes | %d |'%n[30])
w('| 50 | ceiling for fakes-only tests | %d |'%n[50])
w('| 70 | against the real thing in part: two passing runs from two different runs on the image commit, nothing uncovered | %d |'%n[70])
w('| 100 | a real run | %d |'%n[100])
w('')
w('Average Test over the %d rows that are not deprecated: %.1f%%. To reach 75%% about 900 rows would have to move from 50 to 70 (20 points each).'%(len(rows),sum(r['t'] for r in rows)/len(rows)))
w('')
w('## Below 50: %d rows'%len(low))
w('')
for k in sorted(cat):
    v=cat[k]
    w('### %s (%d)'%(k,len(v)))
    w('')
    for r in sorted(v,key=lambda r:r['id']):
        w('* `%s` %d/%d: %s'%(r['id'],r['i'],r['t'],r['feat'][:110].replace('|','/')))
    w('')
w('## At 50: %d rows'%len(r50))
w('')
w('* **%d** need a person or a real machine (Manual: needed): the ceiling for them is a person with the board, the microphone, the phone.'%len(hum))
w('* **%d** have a scenario file under `dist/autotest/scenarios/`: they rise to 70 when two runs pass on one image commit with nothing left uncovered (needs the gate image; the first batch of 63 ran 2026-11-24, 15 failed for scenario reasons and were edited 2026-11-25; none has been run again).'%len(withscn))
w('* **%d** are Manual: none and have no scenario: the **scenario backlog**. By area (most first):'%len(back))
w('')
ar=collections.Counter(area(r) for r in back)
w('| Area | Rows | Area | Rows | Area | Rows |')
w('|---|---|---|---|---|---|')
it=ar.most_common(30)
for i in range(0,len(it),3):
    chunk=it[i:i+3]; cells=[]
    for a,c in chunk: cells+= [a,str(c)]
    while len(cells)<6: cells.append('')
    w('| '+' | '.join(cells)+' |')
w('')
w('## At 70: %d rows'%len(r70))
w('')
w('To reach 100 each needs a real run: **%d** of them are marked Manual: needed (a person at the real machine), the others need a real service or a long soak.'%sum(1 for r in r70 if r['man'].startswith('needed')))
w('')
w('## What moves the number, in order of cost')
w('')
w('1. **Run the 81 existing scenarios twice on the gate image** (about +20 per row that passes): the scenarios exist, the image comes with the gate. Not run today for lack of the image.')
w('2. **Map the tests of category E to their rows and raise 30 to 50 where the tests cover the whole row**: a few hours of review, at most the %d rows of category E (about %.2f points, and fewer once each row is checked: most say in their notes what was not run)'%(len(cat[[k for k in cat if k.startswith('E.')][0]]),len(cat[[k for k in cat if k.startswith('E.')][0]])*20/len(rows))+'.')
w('3. **Write scenarios for the %d backlog rows**: a few days of work for the lanes; each scenario must name what it covers and leave `not-covered` empty before it can raise a row.'%len(back))
w('4. **People with hardware**: the Manual: needed rows (about %d at 50 and %d at 70).'%(len(hum),sum(1 for r in r70 if r['man'].startswith('needed'))))
open('docs/development/TEST-PENDING-MAP.md','w').write('\n'.join(out)+'\n')
print(len(low),{k[:2]:len(v) for k,v in cat.items()}, len(withscn),len(back),len(hum))
