"""Upgrade test: Python image -> Rust image -> Python image on one /config volume.

    docker build -t librand-test:old -f Dockerfile .
    docker build -t librand-test:new -f docker/rust.Dockerfile .
    python handoff/upgrade_test.py FOLDER_WITH_A_FEW_MEDIA_FILES

Uses only its own container and volume (librand-upgrade-test) and port 18765.
"""
import subprocess as sp, json, time, urllib.request as u, sys
S=sys.argv[1]; V='librand-upgrade-test'; N='librand-upgrade-test'; B='http://127.0.0.1:18765'; ck=None
def d(*a,ok=True): r=sp.run(['docker',*a],capture_output=True,text=True,encoding='utf-8'); assert r.returncode==0 or not ok,(a,r.stderr); return (r.stdout+r.stderr).strip()
def start(tag):
    d('rm','-f',N,ok=False); t=time.time()
    d('run','-d','--name',N,'-e','PUID=568','-e','PGID=568','-e','TZ=Europe/Berlin','-e','LIBRAND_PASSWORD=pw','-v',V+':/config','-v',S+':/media:ro','-p','127.0.0.1:18765:8765','librand-test:'+tag)
    while True:
        try: api('GET','/api/auth'); break
        except Exception:
            assert time.time()-t<30, d('logs',N); time.sleep(.05)
    print(f'[{tag}] answers after {time.time()-t:.1f}s (incl. container start)')
def api(m,p,b=None,raw=False,h={}):
    r=u.Request(B+p,method=m,data=None if b is None else json.dumps(b).encode(),headers={'Content-Type':'application/json',**({'Cookie':ck} if ck else {}),**h}); x=u.urlopen(r,timeout=30); y=x.read(); return (x,y) if raw else json.loads(y)
def scan():
    while (s:=api('GET','/api/scan'))['running']: time.sleep(.1)
    return s
def files(): return d('run','--rm','-v',V+':/c','--entrypoint','sh','librand-test:old','-c','cd /c; find . -name "*.jpg" -printf "%f %T@ %u\n" | sort; stat -c "%n %u:%g" . settings.json library.db history.json secret.key')
def db(): return d('run','--rm','-v',V+':/c','--entrypoint','python','librand-test:old','-c',"import sqlite3;print(sqlite3.connect('/c/library.db').execute('select id,path,size,mtime,last_picked,pick_count from media order by id').fetchall())")
F=dict(query='',ignore_case=True,video=True,audio=True)
def snap(): 
    st=api('GET','/api/state'); st={k:st[k] for k in('settings','folders','total','kinds','rolls','ffmpeg','auth')}
    hs=[api('GET',f'/api/history/{i}') for i in range(st['rolls'])]
    for h in hs:
        for i in h['items']: i.pop('file')
    fd=api('POST','/api/feed',{**F,'seed':'abc','cycle':0,'limit':30}); [i.pop('file') for i in fd['items']]
    return st,hs,fd
d('rm','-f',N,ok=False); d('volume','rm','-f',V,ok=False); d('volume','create',V)
start('old'); x,_=api('POST','/api/login',{'password':'pw'},raw=True); ck=x.headers['Set-Cookie'].split(';')[0]
api('POST','/api/folders',{'path':''}); print('scan',scan()['message']); api('POST','/api/settings',{'theme':'dark','pool_window_value':33,'grid_rows':3,'grid_cols':3})
for _ in range(4): api('POST','/api/roll',F)
f=api('POST','/api/feed',{**F,'seed':'abc','cycle':0,'limit':30})
for i in f['items']: api('GET',f"/api/media/{i['id']}/thumb",raw=True)
link=f['items'][0]['file']; a=snap(); a_db=db(); a_f=files()
t=time.time(); d('stop',N); print(f'old stops in {time.time()-t:.1f}s')
start('new'); print('scan on start:',scan()['message']); b=snap(); 
print('state/history/feed identical:',[p==q for p,q in zip(a,b)]); print('database rows identical:',a_db==db()); print('thumbnails + owners untouched:',a_f==files())
print('old login cookie works: True'); keep,ck=ck,None; x,y=api('GET',link,raw=True,h={'Range':'bytes=0-9'}); print('old player link:',x.status,len(y)); ck=keep
api('POST','/api/thumbs/clear'); x,y=api('GET',f"/api/media/{f['items'][1]['id']}/thumb",raw=True); print('new thumbnail made in empty image:',x.status,len(y))
r=api('POST','/api/roll',F); info=api('GET','/api/history/-1')['info']; print('rolled',info['rolled'],'| berlin now',d('run','--rm','-e','TZ=Europe/Berlin','--entrypoint','date','librand-test:old','+%F %T'))
print('health probe exit:',sp.run(['docker','exec',N,'librand-web','healthcheck']).returncode)
print(d('top',N,'-o','pid,uid,gid,comm')); print('memory',d('stats','--no-stream','--format','{{.MemUsage}}',N))
print('logs:\n'+d('logs',N)); t=time.time(); d('stop',N); print(f"new stops in {time.time()-t:.1f}s exit {d('inspect','-f','{{.State.ExitCode}}',N)}")
c_db=None; start('old'); print('back to old, scan:',scan()['message']); s2=snap(); print('old sees rolls',s2[0]['rolls'],'(4 + the one made by new)')
d('rm','-f',N)
# root-owned config folder gets fixed
d('run','--rm','-v',V+':/c','--entrypoint','chown','librand-test:old','-R','0:0','/c'); start('new'); print('after root-owned /config:',files().splitlines()[-5:]); d('rm','-f',N); d('volume','rm',V)
