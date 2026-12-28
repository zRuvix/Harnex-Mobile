#!/usr/bin/env bash
# Starts the simulated phone on http://localhost:8470. `android/build.sh` has to have run before.
set -euo pipefail
cd "$(dirname "$0")"
HERE=$PWD ANDROID=$(cd ../.. && pwd)
[ -f stubs/stubs.jar ] || { mkdir -p stubs/out; javac -nowarn -cp "$ANDROID"/libs/android-all-14-*.jar -d stubs/out $(find stubs/src -name '*.java'); jar cf stubs/stubs.jar -C stubs/out .; }
mkdir -p src/test/resources/com/android/tools
cat > src/test/resources/com/android/tools/test_config.properties <<P
android_merged_manifest=$ANDROID/AndroidManifest.xml
android_merged_assets=
android_resource_apk=$ANDROID/build/resources.apk
android_custom_package=app.harnex.mobile
P
[ "${1:-}" = opening ] && exec mvn -q -B test -Dtest=OpeningTest -Dport=0 "${@:2}"
exec mvn -q -B test -Dtest=PhoneTest -Dport="${PORT:-8470}"
