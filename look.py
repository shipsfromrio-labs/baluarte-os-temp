"""Throwaway: which libraries do the programs of the image open only when they need them, and which are not there?"""
import json, re, sys
sys.path.insert(0, "bench")
import vm
ASK = r"""find /usr/lib /usr/bin -name '*.so*' -printf 'here %f\n'
find /usr/bin /usr/lib -type f \( -perm /111 -o -name '*.so*' \) -exec grep -l -F .note.dlopen {} + | while read -r file; do
  echo "file $file"; systemd-analyze dlopen-metadata --no-pager --json=short "$file"
done
"""
result = vm.boot(sys.argv[1], ASK, timeout=300)
here, file, wanted = set(), "", {}
for line in result.output.splitlines():
    if line.startswith("here "): here.add(line[5:])
    elif line.startswith("file "): file = line[5:]
    elif line.startswith("["):
        for note in json.loads(line): wanted.setdefault(json.dumps(note, sort_keys=True), []).append(file)
    else: print("?", line[:200])
print(result.state, len(here), "libraries", len(wanted), "notes")
for note, files in sorted(wanted.items()):
    note = json.loads(note); names = re.findall(r"lib[^\s,\"']+", str(note.get("soname") or note))
    print("HERE   " if set(names) & here else "MISSING", note, files[:3], len(files))
