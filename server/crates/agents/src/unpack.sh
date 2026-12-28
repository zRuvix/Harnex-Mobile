# Small servers come without bzip2 and unzip, and some installers need one of them. Python stands in.
if command -v python3 > /dev/null; then
  helpers=$(mktemp -d)
  trap 'rm -r "$helpers"' EXIT
  if ! command -v bzip2 > /dev/null; then
    cat > "$helpers/bzip2" <<'PYTHON'
#!/usr/bin/env python3
import bz2, shutil, sys
shutil.copyfileobj(bz2.open(sys.stdin.buffer), sys.stdout.buffer)
PYTHON
    chmod +x "$helpers/bzip2"
  fi
  if ! command -v unzip > /dev/null; then
    cat > "$helpers/unzip" <<'PYTHON'
#!/usr/bin/env python3
import os, sys, zipfile
words, to, files = iter(sys.argv[1:]), '.', []
for word in words:
    if word == '-d':
        to = next(words)
    elif not word.startswith('-'):
        files.append(word)
with zipfile.ZipFile(files[0]) as packed:
    for each in packed.infolist():
        if len(files) > 1 and each.filename not in files[1:]:
            continue
        # It keeps every file inside of the folder, whatever its name says.
        path, mode = packed.extract(each, to), each.external_attr >> 16
        if mode & 0o170000 == 0o120000:
            goal = packed.read(each).decode()
            os.remove(path)
            os.symlink(goal, path)
        elif mode:
            os.chmod(path, mode & 0o777)
PYTHON
    chmod +x "$helpers/unzip"
  fi
  export PATH="$PATH:$helpers"
fi
