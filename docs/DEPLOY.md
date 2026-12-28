# Building and deploying

All of it builds on Ubuntu 24.04, with nothing from Google's servers.

```sh
sudo apt install musl-tools gcc-aarch64-linux-gnu aapt dalvik-exchange zipalign apksigner \
  openjdk-21-jdk openjdk-8-jre-headless maven zip unzip
rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl

tools/build-server.sh                    # out/server/harnex-x86_64 and harnex-aarch64
tools/pack-server.sh                     # out/harnex-server.tar.gz
(cd app && npm ci && npm run build)      # app/dist
mvn -f android/deps.pom dependency:copy-dependencies dependency:copy@more -DoutputDirectory="$PWD/android/libs"
android/build.sh                         # out/Harnex-Mobile-1.3.0.apk
```

`android/build.sh` signs with `android/keys/harnex.keystore` and the password in `android/keys/password.txt`. An update only installs over an app that is signed with the same key. Both files are private, and `.gitignore` leaves them out of the repository. For a build of your own, make a key once and keep it:

```sh
mkdir -p android/keys && openssl rand -hex 16 > android/keys/password.txt
keytool -genkeypair -keystore android/keys/harnex.keystore -storetype PKCS12 -alias harnex \
  -keyalg RSA -keysize 3072 -validity 12000 -storepass "$(cat android/keys/password.txt)" -dname "CN=Harnex Mobile"
```

To put your build on a phone that has the released one, take that one off first. On the server, everything stays.

To make a new version, raise `version` in `server/Cargo.toml` and give `VERSION=1.3.0 VERSION_CODE=5` to `android/build.sh`. The APK carries the server programs. After you install it, the app offers to update the server.

## Releases

A release is built and signed by the maintainer, and its APK, `harnex-server.tar.gz` and `SHA256SUMS` are put on the releases page. The workflow in `.github/workflows/build.yml` only makes test builds. They are signed with a key that is thrown away and are named `TEST-BUILD`.

## Tests

```sh
(cd server && cargo test)                # the harness, tools, sandbox, server
python3 tests/practice_model.py 8399     # an endpoint for Harnex's own agent: key "practice"
python3 tests/practice_any.py 8398       # one that Claude Code, Codex and the others can use too
android/tests/net/run.sh                 # SSH, pairing, setup and tunnels against a real sshd
android/tests/phone/run.sh               # the Android side on a simulated Android 14
```

## Without systemd

`harnex install` makes the service `harnex.service`. Where there is no systemd, it starts Harnex itself and has cron start it with the server.
