import json, os, subprocess, tempfile, sys
from pathlib import Path
modern, older = (Path(v).resolve() for v in sys.argv[1:])
with tempfile.TemporaryDirectory() as d:
    root=Path(d)
    repo=root/'repo'
    repo.mkdir()
    home=root/'home'
    home.mkdir()
    env=dict(PATH=os.environ['PATH'],HOME=str(home),USERPROFILE=str(home),SLEEK_HOME=str(home/'.sleek'),GIT_ALLOW_PROTOCOL='file',GIT_CONFIG_NOSYSTEM='1',GIT_CONFIG_GLOBAL=os.devnull,GIT_AUTHOR_NAME='Fixture',GIT_COMMITTER_NAME='Fixture',GIT_AUTHOR_EMAIL='test@example.invalid',GIT_COMMITTER_EMAIL='test@example.invalid',GIT_AUTHOR_DATE='2000-01-01T00:00:00Z',GIT_COMMITTER_DATE='2000-01-01T00:00:00Z')
    def git(*args): return subprocess.check_output(['git',*args],cwd=repo,env=env)
    def call(binary,*args): return subprocess.check_output([binary,"project",*args,"--json"],cwd=root,env=env)
    git('init','-q','--template=','--object-format=sha1','-b','trunk')
    (repo/'.gitattributes').write_bytes(b'* -text\n')
    active="active/routing.txt"
    for folder,key in [("active","amber"),("archive","violet")]:
        (repo/folder).mkdir()
        lines=[f"parameter_{i}=sample" for i in range(120)]
        lines[59:61]=["retry_policy",f"route={key}"]
        (repo/folder/"routing.txt").write_bytes(("\n".join(lines)+"\n").encode())
    git("add",".")
    git("commit","-qm","Two routing policies")
    call(modern,"add","demo","--description","synthetic","--local",str(repo),"--branch","trunk")
    pin=json.loads(call(modern,"inspect","demo"))["commit"]
    assert pin==git("rev-parse","HEAD").decode().strip()
    (repo/active).write_text("dirty")
    print("Fixture",pin)
    for binary,label,scoped in [(modern,"baseline",False),(modern,"guided",True),(older,"legacy",False)]:
        help_text=subprocess.check_output([binary,"--help"],cwd=root,env=env)
        if label=="legacy":
            assert b"--lines START-END" not in help_text and b"--path PATH" not in help_text
        for run in range(3):
            query=["search","demo",pin,"retry_policy"]
            if scoped: query.extend(["--path","active","--limit","5"])
            search=call(binary,*query)
            sr=json.loads(search)
            assert len(sr["matches"])==(1 if scoped else 2) and not sr["truncated"]
            hit,=[h for h in sr["matches"] if h["path"]==active]
            assert hit["line"]==60 and hit["text"]=="retry_policy" and sr["commit"]==pin
            args=["read","demo",sr["commit"],hit["path"]]
            if scoped: args.extend(["--lines",f"{hit['line']}-{hit['line']+1}"])
            read=call(binary,*args)
            rr=json.loads(read)
            lines=rr["text"].splitlines(True)
            assert rr["commit"]==pin and rr["path"]==active
            assert (lines if scoped else lines[59:61])==["retry_policy\n","route=amber\n"]
            if run==0: print(label,"search",len(search),"read",len(read),"total",len(search)+len(read))
