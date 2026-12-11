"""Usage: python3 measure.py BASE_BINARY R1_BINARY R2_BINARY NEW_OUTPUT_DIR"""
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

base, r1, r2, output = map(lambda s: Path(s).resolve(), sys.argv[1:])
output.mkdir(parents=True, exist_ok=False)
# Synthetic serialized asset manifest. The reviewed value is the numeric suffix.
entries = [{"path": f'images/{i:04d}/"tile".png', "transform": "scale(2)"} for i in range(600)]
manifest = json.dumps({"assets": entries, "review_key": 73841}, separators=(",", ":"))
files = {
    "asset.json": manifest + "\n",
    "plain.txt": "x" * (len(manifest) - len("review_key=73841")) + "review_key=73841\n",
    "route.txt": "route=amber\n",
    "windows.txt": "".join(f"row {i:02d} " + "m" * 250 + "\n" for i in range(30)),
    "guard.txt": "g" * (65536-5) + "EDGE1\n" + "g" * (65537-5) + "EDGE2\n",
    "big.txt": "short_marker\n" + "q" * (1048577-13),
}
def search(binary, label, path, literal, flags=()):
    return binary, label, ["search", "demo", "PIN", literal, *flags], path

def read(binary, label, path, flags=()):
    return binary, label, ["read", "demo", "PIN", path, *flags], path

cases = [
    search(base,"small-default","route.txt","route=amber"),
    search(base,"manifest-default","asset.json",'"review_key"'),
    search(r2,"manifest-scoped","asset.json",'"review_key"',["--path","asset.json","--limit","1"]),
    read(r1,"manifest-line","asset.json",["--lines","1-1"]),
    read(r1,"plain-line","plain.txt",["--lines","1-1"]),
    search(r2,"edge-at","guard.txt","EDGE1",["--path","guard.txt","--limit","1"]),
    search(r2,"edge-over","guard.txt","EDGE2",["--path","guard.txt","--limit","1"]),
    read(r1,"edge-recover","guard.txt",["--lines","2-2"]),
    search(r2,"blob-search","big.txt","short_marker",["--path","big.txt","--limit","1"]),
    read(r1,"blob-reject","big.txt",["--lines","1-1"]),
    read(r1,"window-a","windows.txt",["--lines","1-10"]),
    read(r1,"window-b","windows.txt",["--lines","6-15"]),
    read(r1,"window-c","windows.txt",["--lines","11-20"]),
    read(r1,"window-union","windows.txt",["--lines","1-20"]),
]
rows = []
for repeat in range(1,4):
    with tempfile.TemporaryDirectory() as d:
        root=Path(d)
        repo=root/"source"
        repo.mkdir()
        home=root/"home"
        home.mkdir()
        env={k:os.environ[k] for k in ("PATH","WINDIR","SystemRoot","TEMP","TMP") if k in os.environ}
        env.update(HOME=str(home), USERPROFILE=str(home), SLEEK_HOME=str(home/".sleek"),
                   GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull, GIT_ALLOW_PROTOCOL="file",
                   GIT_AUTHOR_NAME="Fixture", GIT_COMMITTER_NAME="Fixture",
                   GIT_AUTHOR_EMAIL="fixture@example.invalid",GIT_COMMITTER_EMAIL="fixture@example.invalid",
                   GIT_AUTHOR_DATE="2000-01-01T00:00:00Z",GIT_COMMITTER_DATE="2000-01-01T00:00:00Z")
        def git(*args):
            return subprocess.check_output(["git",*args],cwd=repo,env=env)
        git("init","-q","--template=","--object-format=sha1","-b","trunk")
        git("config","core.autocrlf","false")
        for path,body in files.items():
            (repo/path).write_bytes(body.encode())
        git("add",".")
        git("commit","-qm","Synthetic retrieval output study")
        pin=git("rev-parse","HEAD").decode().strip()
        def cli(binary,args):
            return subprocess.run([binary,"project",*args,"--json"],cwd=root,env=env,capture_output=True)
        cli(base,["add","demo","--description","Fixture","--local",str(repo),"--branch","trunk"]).check_returncode()
        assert json.loads(cli(base,["inspect","demo"]).stdout)["commit"]==pin
        for binary,label,args,path in cases:
            argv=[pin if x=="PIN" else x for x in args]
            start=time.perf_counter_ns()
            proc=cli(binary,argv)
            elapsed=time.perf_counter_ns()-start
            result=json.loads(proc.stdout)
            if label in ("edge-over","blob-reject"):
                expected="oversized or incomplete" if label=="edge-over" else "1 MiB"
                assert proc.returncode and expected in result["error"]["message"]
            else:
                assert proc.returncode==0 and result["commit"]==pin
                if args[0]=="read":
                    lo,hi=map(int,args[-1].split("-"))
                    assert result["actual"]=={"start":lo,"end":hi}
                    assert result["text"]=="".join(files[path].splitlines(True)[lo-1:hi])
                else:
                    hits=[{"path":path,"line":i,"text":line} for i,line in enumerate(files[path].splitlines(),1) if args[3] in line]
                    assert result["matches"]==hits and len(hits)==1 and not result["truncated"]
            for stream in ("stdout","stderr"):
                dest=output/(label+"."+stream)
                data=getattr(proc,stream)
                if repeat==1: dest.write_bytes(data)
                else: assert dest.read_bytes()==data
            rows.append(dict(repeat=repeat,case=label,argv=["project",*argv,"--json"],binary={base:"base",r1:"R1",r2:"R2"}[binary],
                             exit=proc.returncode,stdout_bytes=len(proc.stdout),stderr_bytes=len(proc.stderr),wall_ns=elapsed,
                             stdout_sha256=hashlib.sha256(proc.stdout).hexdigest()))
            if repeat==1: print(label,len(proc.stdout),proc.returncode)
(output/"runs.json").write_text(json.dumps(rows,indent=2)+"\n")
print(pin,len(rows),"checked calls")
