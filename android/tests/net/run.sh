#!/usr/bin/env bash
# The way from the phone to the server, against a real sshd and the real server program.
# It makes a user named harnextest, so run it as root in a container you can throw away.
#   needs: openssh-server sudo python3 openjdk-21-jdk, android/build.sh and tools/build-server.sh before
set -euo pipefail
cd "$(dirname "$0")"
ANDROID=$(cd ../.. && pwd) WORK=${WORK:-/tmp/harnex-net-test}
[ "$(id -u)" = 0 ] || { echo "Run it as root in a container"; exit 1; }
export JAVA_TOOL_OPTIONS=
mkdir -p "$WORK"/{keys,classes} /run/sshd
id harnextest > /dev/null 2>&1 || { useradd -m -s /bin/bash harnextest; echo 'harnextest ALL=(ALL) NOPASSWD:ALL' > /etc/sudoers.d/harnextest; }
usermod -p '*' harnextest
for kind in ecdsa ed25519 rsa; do [ -f "$WORK/host_$kind" ] || ssh-keygen -q -t $kind -N '' -f "$WORK/host_$kind"; done
[ -f "$WORK/keys/ed" ] || { ssh-keygen -q -t ed25519 -N '' -f "$WORK/keys/ed"; ssh-keygen -q -t rsa -b 2048 -m PEM -N '' -f "$WORK/keys/rsa"; ssh-keygen -q -t ecdsa -N 'open sesame' -f "$WORK/keys/ec"; ssh-keygen -q -t ed25519 -N 'open sesame' -f "$WORK/keys/ed2"; }
printf '%s\n' 'Port 2222' 'ListenAddress 127.0.0.1' "HostKey $WORK/host_ecdsa" "HostKey $WORK/host_ed25519" "HostKey $WORK/host_rsa" "PidFile $WORK/sshd.pid" 'UsePAM no' > "$WORK/sshd.conf"
install -d -o harnextest -g harnextest -m 700 /home/harnextest/.ssh
cat "$WORK"/keys/*.pub > /home/harnextest/.ssh/authorized_keys
chown harnextest: /home/harnextest/.ssh/authorized_keys && chmod 600 /home/harnextest/.ssh/authorized_keys
/usr/sbin/sshd -f "$WORK/sshd.conf" -E "$WORK/sshd.log"
trap 'kill "$(cat "$WORK/sshd.pid")" || true' EXIT
CP="$ANDROID/build/app.jar:$(ls "$ANDROID"/libs/jsch-*.jar):$(ls "$ANDROID"/libs/eddsa-*.jar):$(ls "$ANDROID"/libs/android-all-10*.jar)"
javac -nowarn -d "$WORK/classes" -cp "$CP" app/harnex/mobile/net/*.java
java -cp "$WORK/classes:$CP" app.harnex.mobile.net.NetTest "$WORK/keys" "$ANDROID/../out/server/harnex-$(uname -m).gz"

# The same on bad lines: slow and uneven, then one that breaks every megabyte or so.
slow() {
  python3 slow_line.py 2223 2222 "$1" "$2" ${3:+"$3"} & LINE=$!
  sleep 1
  java ${3:+-Dbreaks=1} -Dport=2223 -cp "$WORK/classes:$CP" app.harnex.mobile.net.SlowTest "$WORK/keys/ed" "$ANDROID/../out/server/harnex-$(uname -m).gz" "$4" || { kill $LINE; exit 1; }
  kill $LINE; wait $LINE 2> /dev/null || true
}
slow 1500 60 '' bytes
slow 2000 60 '' install
slow 2000 60 1000 install
