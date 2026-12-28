#!/bin/sh
# Puts Harnex on this server from the files next to this script, then shows the code for the phone.
# Nothing is downloaded, apart from Git when it is missing.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
[ "$(uname -s)" = Linux ] || { echo "Harnex needs Linux."; exit 1; }
case "$(uname -m)" in
  x86_64 | amd64) arch=x86_64 ;;
  aarch64 | arm64) arch=aarch64 ;;
  *) echo "There is no Harnex for this processor: $(uname -m)"; exit 1 ;;
esac
(cd "$here" && grep "harnex-$arch\$" SHA256SUMS | sha256sum -c - > /dev/null) || { echo "harnex-$arch is missing or broken. Copy the archive again."; exit 1; }
chmod +x "$here/harnex-$arch"
"$here/harnex-$arch" install --quiet
exec "$HOME/.harnex/bin/harnex" pair "$@"
