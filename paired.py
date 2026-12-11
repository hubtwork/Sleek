import json, os, subprocess, tempfile
from pathlib import Path
binary=Path('target/debug/sleek').resolve()
with tempfile.TemporaryDirectory() as d:
    root=Path(d)
    repo=root/'repo'
    repo.mkdir()
    home=root/'home'
    home.mkdir()
    env=dict(PATH=os.environ['PATH'],HOME=str(home),USERPROFILE=str(home),SLEEK_HOME=str(home/'.sleek'),GIT_ALLOW_PROTOCOL='file',GIT_CONFIG_NOSYSTEM='1',GIT_CONFIG_GLOBAL=os.devnull,GIT_AUTHOR_NAME='Fixture',GIT_COMMITTER_NAME='Fixture',GIT_AUTHOR_EMAIL='test@example.invalid',GIT_COMMITTER_EMAIL='test@example.invalid',GIT_AUTHOR_DATE='2000-01-01T00:00:00Z',GIT_COMMITTER_DATE='2000-01-01T00:00:00Z')
    def git(*args): return subprocess.check_output(['git',*args],cwd=repo,env=env)
    def cli(*args): return json.loads(subprocess.check_output([binary,'project',*args,'--json'],cwd=root,env=env))
    git('init','-q','--template=','--object-format=sha1','-b','trunk')
    (repo/'.gitattributes').write_bytes(b'* -text\n')
    cases=[('ascii.txt',b'\n'),('crlf.txt',b'\r\n')]
    for name,sep in cases:
        (repo/name).write_bytes(sep.join([b'header',b'needle=amber',b'end',b'']))
    git('add','.')
    git('commit','-qm','Frozen paired read fixture')
    cli('add','demo','--description','synthetic','--local',str(repo),'--branch','trunk')
    pin=cli('inspect','demo')['commit']
    assert pin==git('rev-parse','HEAD').decode().strip()=='de5a53ce70ce759a5b1ce1eaef6054f83c13fe61'
    for name,sep in cases:
        (repo/name).write_bytes(b'dirty')
        s=cli('search','demo',pin,'needle','--path',name)
        row,=s['matches']
        n=row['line']
        r=cli('read','demo',s['commit'],row['path'],'--lines',f'{n}-{n}')
        assert s['commit']==r['commit']==pin and r['path']==row['path']==name and n==2
        assert r['actual']=={'start':n,'end':n} and r['text'].encode()==b'needle=amber'+sep
        assert row['text']+'\n'==r['text'] and not s['truncated']
        print(f"{name}:{n}  search {row['text']!r}  read {r['text']!r}")
    print('Fixture '+pin)
