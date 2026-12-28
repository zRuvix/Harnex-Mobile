#!/usr/bin/env bash
# One archive with both server programs and the installer, for setting up a server by hand.
set -euo pipefail
cd "$(dirname "$0")/../out"
work=$(mktemp -d)
mkdir "$work/harnex-server"
cp server/harnex-x86_64 server/harnex-aarch64 server/SHA256SUMS ../deploy/install.sh "$work/harnex-server/"
tar -C "$work" --owner=0 --group=0 -czf harnex-server.tar.gz harnex-server
ls -l harnex-server.tar.gz
