#!/usr/bin/env bash
# Builds the APK without Gradle and without anything from Google's servers.
#
#   apt install aapt dalvik-exchange zipalign apksigner openjdk-21-jdk openjdk-8-jre-headless maven zip unzip
#   mvn -f android/deps.pom dependency:copy-dependencies -DoutputDirectory="$PWD/android/libs"
#
#   tools/build-server.sh          first, so that the server programs can go in
#   (cd app && npm ci && npm run build)
#   android/build.sh               with KEYSTORE and KEY_PASS, or the files in android/keys
set -euo pipefail
cd "$(dirname "$0")"
LIBS=${LIBS:-$PWD/libs}
KEYSTORE=${KEYSTORE:-$PWD/keys/harnex.keystore}
KEY_ALIAS=${KEY_ALIAS:-harnex}
KEY_PASS=${KEY_PASS:-$(cat keys/password.txt)}
VERSION=${VERSION:-1.3.0}
VERSION_CODE=${VERSION_CODE:-5}
JAVA8=${JAVA8:-/usr/lib/jvm/java-8-openjdk-amd64/jre/bin/java}
MIN=26 TARGET=35 SDK=build/sdk SERVER=../out/server
export JAVA_TOOL_OPTIONS=
JAVA=$(javac -version 2>&1 | sed -n 's/^javac \([0-9]*\).*/\1/p')
[ "${JAVA:-0}" -ge 21 ] || { echo "This needs Java 21 or newer as javac. Set JAVA_HOME and PATH to it."; exit 1; }
FULL=$(ls "$LIBS"/android-all-16*.jar) RES=$(ls "$LIBS"/android-all-14*.jar) OLD=$(ls "$LIBS"/android-all-10*.jar)
RUNTIME=("$LIBS"/jsch-*.jar "$LIBS"/eddsa-*.jar)
# A new folder for each build, so nothing old gets into the package.
mkdir -p $SDK
OUT=$(mktemp -d "$PWD/build/$(date +%H%M%S)-XXXX")
mkdir -p "$OUT"/{assets/app,assets/server,gen,classes,all,plain,dex}

echo "1 Android itself"
[ -f $SDK/code.jar ] || { cp "$FULL" $SDK/code.jar; chmod u+w $SDK/code.jar; zip -q -d $SDK/code.jar 'kotlin/*' 'kotlinx/*' > /dev/null || true; }
[ -f $SDK/res.apk ] || { mkdir -p $SDK/res; (cd $SDK/res && unzip -q -o "$RES" resources.arsc AndroidManifest.xml 'res/*' && zip -q -r -0 ../res.apk .); }

# The program that handles lambdas runs on Java 8 and only reads classes of its time.
[ -f $SDK/old.jar ] || python3 - "$OLD" $SDK/old.jar <<'P'
import os, sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as old, zipfile.ZipFile(sys.argv[2] + ".part", "w", zipfile.ZIP_STORED) as new:
    for each in old.infolist():
        if each.filename.endswith(".class"):
            code = old.read(each)
            new.writestr(each.filename, code[:6] + min(int.from_bytes(code[6:8], "big"), 52).to_bytes(2, "big") + code[8:])
os.rename(sys.argv[2] + ".part", sys.argv[2])
P

echo "2 Pages and server programs"
cp -r ../app/dist/. "$OUT/assets/app/"
cp ../LICENSES.txt "$OUT/assets/app/licenses.txt"
python3 - "$SERVER" "$VERSION" "$OUT/assets/server" <<'P'
import gzip, hashlib, json, pathlib, sys
server, version, out = pathlib.Path(sys.argv[1]), sys.argv[2], pathlib.Path(sys.argv[3])
about = {"version": version, "sizes": {}, "sums": {}}
for arch in ("aarch64", "x86_64"):
    packed = (server / f"harnex-{arch}.gz").read_bytes()
    whole = gzip.decompress(packed)
    assert whole[:4] == b"\x7fELF"
    about["sizes"][arch], about["sums"][arch] = len(whole), hashlib.sha256(whole).hexdigest()
    # Not .gz: the packager would unpack those.
    (out / f"harnex-{arch}.bin").write_bytes(packed)
(out / "about.json").write_text(json.dumps(about))
P
PACK=(aapt package -f -M AndroidManifest.xml -S res -I $SDK/res.apk --min-sdk-version $MIN --target-sdk-version $TARGET --version-code "$VERSION_CODE" --version-name "$VERSION")
"${PACK[@]}" -m -J "$OUT/gen"

echo "3 Java"
CP=$(IFS=:; echo "${RUNTIME[*]}")
find src "$OUT/gen" -name '*.java' > "$OUT/files.txt"
javac -source 8 -target 8 -nowarn -Xlint:-options -encoding UTF-8 -cp "$CP:$SDK/code.jar" -d "$OUT/classes" @"$OUT/files.txt"
(cd "$OUT/classes" && jar cf ../../app.jar .)
"${PACK[@]}" -A "$OUT/assets" -0 bin -F "$OUT/resources.apk" && mv "$OUT/resources.apk" build/resources.apk
[ "${1:-}" = java ] && exit 0

echo "4 For Android"
for jar in "${RUNTIME[@]}"; do (cd "$OUT/all" && unzip -q -o "$jar" '*.class' -x 'META-INF/*' 2> /dev/null); done
cp -r "$OUT/classes/." "$OUT/all/"
# Android has no LambdaMetafactory, so lambdas become plain classes.
RETRO=$(ls "$LIBS"/retrolambda-*.jar)
"$JAVA8" -Dretrolambda.inputDir="$OUT/all" -Dretrolambda.outputDir="$OUT/plain" -Dretrolambda.classpath="$OUT/all:$SDK/old.jar" -Dretrolambda.bytecodeVersion=52 \
  -javaagent:"$RETRO" -jar "$RETRO" > "$OUT/retrolambda.log" 2>&1 || { grep -E 'ERROR|Caused' "$OUT/retrolambda.log" | head; exit 1; }
if grep -rl -a 'java/lang/invoke/LambdaMetafactory' "$OUT/plain"; then echo "A lambda is left"; exit 1; fi
dalvik-exchange --dex --min-sdk-version=$MIN --output="$OUT/dex/classes.dex" "$OUT/plain"

echo "5 The package"
"${PACK[@]}" -A "$OUT/assets" -0 bin -0 woff2 -F "$OUT/unsigned.apk"
(cd "$OUT/dex" && zip -q ../unsigned.apk classes.dex)
zipalign -f -p 4 "$OUT/unsigned.apk" "$OUT/aligned.apk"
mkdir -p ../out
APK=../out/Harnex-Mobile-$VERSION.apk
apksigner sign --ks "$KEYSTORE" --ks-key-alias "$KEY_ALIAS" --ks-pass "pass:$KEY_PASS" --key-pass "pass:$KEY_PASS" --min-sdk-version $MIN --v1-signing-enabled false --v2-signing-enabled true --v3-signing-enabled true --v4-signing-enabled false --out "$APK" "$OUT/aligned.apk"
apksigner verify --min-sdk-version $MIN "$APK" && ls -l "$APK"
