//! What Harnex brings for these agents, in a folder of its own: a new enough Node.js, a place for
//! programs from npm, and the two adapters. Nothing of it needs root, and nothing on the server
//! itself is changed by it.

use std::path::{Path, PathBuf};

/// The adapters' versions are fixed, so that an update of theirs cannot change what Harnex starts.
pub const ADAPTERS: &[(&str, &str)] = &[("@agentclientprotocol/claude-agent-acp", "0.120.1"), ("@agentclientprotocol/codex-acp", "2.18.0")];

#[derive(Clone, Debug)]
pub struct Tools(pub PathBuf);

impl Tools {
    /// The newest agents want this Node.js, and Ubuntu 24.04 still has 18.
    pub const NODE: u32 = 24;

    /// Where programs are looked for, before the person's own places.
    pub fn folders(&self) -> Vec<PathBuf> {
        let mut all = vec![self.0.join("npm/bin"), self.0.join("bin"), self.0.join("node/bin")];
        if let Some(home) = std::env::var_os("HOME") {
            all.extend([".local/bin", ".opencode/bin", ".grok/bin", ".cargo/bin"].iter().map(|folder| Path::new(&home).join(folder)));
        }
        all
    }

    /// The person's own PATH with these in front.
    pub fn path(&self, own: &str) -> String {
        let mut parts: Vec<String> = self.folders().iter().map(|folder| folder.display().to_string()).collect();
        parts.extend(own.split(':').filter(|part| !part.is_empty()).map(str::to_string));
        let mut seen = std::collections::HashSet::new();
        parts.retain(|part| seen.insert(part.clone()));
        parts.join(":")
    }

    pub fn find(&self, program: &str, own: &str) -> Option<PathBuf> {
        which::which_in(program, Some(self.path(own)), "/").ok()
    }

    pub fn adapter(&self, package: &str) -> PathBuf {
        let version = ADAPTERS.iter().find(|(name, _)| *name == package).map_or("0", |(_, version)| version);
        self.0.join("adapters").join(format!("{}-{version}", package.rsplit('/').next().unwrap_or(package)))
    }

    /// Gets Node.js from its makers and checks it against the sums they publish next to it.
    pub fn get_node(&self) -> String {
        format!(
            r#"if ! {tools}/node/bin/node -e 'process.exit(process.versions.node.split(".")[0] >= {node} ? 0 : 1)' 2> /dev/null; then
  echo "Getting Node.js {node} from nodejs.org"
  case "$(uname -m)" in aarch64 | arm64) cpu=arm64 ;; x86_64) cpu=x64 ;; *) echo "There is no Node.js for this processor"; exit 1 ;; esac
  work=$(mktemp -d {tools}/get.XXXXXX)
  trap 'rm -rf "$work"' EXIT
  curl -fsSL "https://nodejs.org/dist/latest-v{node}.x/SHASUMS256.txt" -o "$work/sums"
  name=$(grep -o "node-v[0-9.]*-linux-$cpu.tar.gz" "$work/sums" | head -1)
  [ -n "$name" ]
  curl -fsSL "https://nodejs.org/dist/latest-v{node}.x/$name" -o "$work/$name"
  (cd "$work" && grep " $name\$" sums | sha256sum -c - > /dev/null)
  mkdir "$work/node"
  tar -xzf "$work/$name" -C "$work/node" --strip-components 1
  rm -rf {tools}/node.old
  if [ -e {tools}/node ]; then mv {tools}/node {tools}/node.old; fi
  mv "$work/node" {tools}/node
  rm -rf {tools}/node.old "$work"
  trap - EXIT
fi
"#,
            tools = quoted(&self.0),
            node = Self::NODE,
        )
    }

    pub fn npm(&self, package: &str) -> String {
        format!("npm install -g --prefix {}/npm --no-audit --no-fund --loglevel=error {package}\n", quoted(&self.0))
    }

    /// Chromium, as Playwright's makers build it for both kinds of processor, with what it needs from the
    /// system. Newer Ubuntus only let programs with a profile make a sandbox, so it gets one.
    pub fn get_browser(&self) -> String {
        format!(
            r#"set -eo pipefail
mkdir -p {tools}/browsers
{node}export PATH={tools}/node/bin:$PATH PLAYWRIGHT_BROWSERS_PATH={tools}/browsers
echo "Getting Chromium"
npm install -g --prefix {tools}/npm --no-audit --no-fund --loglevel=error playwright@latest
{tools}/npm/bin/playwright install --no-shell chromium
root=""
if [ "$(id -u)" != 0 ]; then root=sudo; fi
echo "Getting what it needs from the system. This may ask for your password."
$root env PATH="$PATH" {tools}/npm/bin/playwright install-deps chromium
if [ -d /etc/apparmor.d ] && [ "$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns 2> /dev/null)" = 1 ]; then
  echo "Allowing its sandbox"
  printf 'abi <abi/4.0>,
include <tunables/global>
profile harnex-chromium %s/browsers/chromium-*/chrome-linux*/chrome flags=(unconfined) {{
  userns,
}}
' {tools} | $root tee /etc/apparmor.d/harnex-chromium > /dev/null
  $root apparmor_parser -r /etc/apparmor.d/harnex-chromium
fi
echo
echo "The browser is here."
"#,
            tools = quoted(&self.0),
            node = self.get_node(),
        )
    }

    /// Where the package manager for Python puts things.
    pub fn uv_env(&self) -> String {
        format!("export UV_TOOL_DIR={0}/uv UV_TOOL_BIN_DIR={0}/bin UV_PYTHON_INSTALL_DIR={0}/python PATH={0}/bin:$PATH\n", quoted(&self.0))
    }

    /// Something from Python's index, in a place of its own. `uv` comes from there too and is checked.
    pub fn uv(&self, package: &str) -> String {
        format!(
            r#"{env}if ! command -v uv > /dev/null; then
  echo "Getting uv from pypi.org"
  python3 - {tools}/bin <<'PYTHON'
import hashlib, io, json, os, platform, sys, urllib.request, zipfile
cpu = {{"aarch64": "aarch64", "arm64": "aarch64", "x86_64": "x86_64"}}[platform.machine()]
files = json.load(urllib.request.urlopen("https://pypi.org/pypi/uv/json"))["urls"]
wheel = next(f for f in files if f["filename"].endswith(cpu + ".whl") and "manylinux" in f["filename"])
data = urllib.request.urlopen(wheel["url"]).read()
if hashlib.sha256(data).hexdigest() != wheel["digests"]["sha256"]:
    sys.exit("uv did not arrive whole")
with zipfile.ZipFile(io.BytesIO(data)) as wheel:
    name = next(n for n in wheel.namelist() if n.endswith("/scripts/uv"))
    place = os.path.join(sys.argv[1], "uv")
    with open(place, "wb") as out:
        out.write(wheel.read(name))
    os.chmod(place, 0o755)
PYTHON
fi
uv tool install --upgrade --python ">=3.12" {package}
"#,
            env = self.uv_env(),
            tools = quoted(&self.0),
        )
    }

    pub fn get_adapter(&self, package: &str) -> String {
        let folder = self.adapter(package);
        let version = ADAPTERS.iter().find(|(name, _)| *name == package).map_or("latest", |(_, version)| version);
        // The program itself is here already, so the copy that adapters bring along is left out.
        format!(
            "if [ ! -f {folder}/ready ]; then\n  echo \"Getting its adapter\"\n  mkdir -p {folder}\n  echo '{{ \"private\": true }}' > {folder}/package.json\n  (cd {folder} && npm install --omit=optional --ignore-scripts --no-audit --no-fund --loglevel=error {package}@{version})\n  echo {version} > {folder}/ready\nfi\n",
            folder = quoted(&folder)
        )
    }
}

/// A path the way a shell reads it.
pub(crate) fn quoted(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_own_places_come_first() {
        let path = Tools("/x/tools".into()).path("/usr/bin:/bin:/usr/bin");
        assert!(path.starts_with("/x/tools/npm/bin:/x/tools/bin:/x/tools/node/bin:"));
        assert_eq!(path.matches("/usr/bin").count(), 1);
    }
}
