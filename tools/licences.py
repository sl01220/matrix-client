"""LICENSES/rust-crates.txt: the licence texts of every library inside the CardputerZero program.
usage: tools/licences.py   (after ./cross.sh, so that the sources are there)"""
import collections,json,pathlib,subprocess
T="aarch64-unknown-linux-musl"
m=json.loads(subprocess.check_output(["cargo","metadata","--format-version=1","--filter-platform",T]))
used=set(subprocess.check_output(["cargo","tree","--target",T,"-e","normal","--prefix","none","-f","{p}"],text=True).replace(" (*)","").splitlines())
used={tuple(x.split()[:2]) for x in used if x}
texts=collections.defaultdict(list); bare=[]
for p in sorted(m["packages"],key=lambda p:(p["name"],p["version"])):
    if (p["name"],"v"+p["version"]) not in used or p["source"] is None: continue
    tag=f'{p["name"]} {p["version"]} ({p["license"] or "see its repository"})'
    fs=[f for f in sorted(pathlib.Path(p["manifest_path"]).parent.iterdir()) if f.is_file() and f.name.upper().startswith(("LICENSE","LICENCE","COPYING","NOTICE","COPYRIGHT"))]
    if not fs: bare.append(tag+"  "+(p["repository"] or ""))
    for f in fs: texts[f.read_text(errors="replace").strip()].append(tag)
with open("LICENSES/rust-crates.txt","w") as o:
    o.write("Libraries inside Matrix Client, with their licences.\n\nWithout a licence file of their own, under the licence named here:\n"+"\n".join(bare)+"\n")
    for t,w in texts.items(): o.write("\n"+"="*80+"\n"+"\n".join(sorted(set(w)))+"\n"+"-"*80+"\n"+t+"\n")
print(len(texts),"texts,",len(bare),"without")
