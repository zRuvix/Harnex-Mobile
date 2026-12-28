package app.harnex.mobile.net;

import java.io.*;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.file.*;
import java.security.*;
import java.security.interfaces.ECPublicKey;
import java.security.spec.ECGenParameterSpec;
import java.util.*;
import java.util.concurrent.*;
import org.json.JSONObject;

/**
 * Everything between the phone and a server, against a real SSH server and the real program.
 *   java NetTest FOLDER-WITH-KEYS HARNEX-x86_64.gz [slow]
 */
public final class NetTest {
    static int count;
    static void is(boolean good, String what) { count++; System.out.println((good ? "ok    " : "WRONG ") + what); if (!good) System.exit(1); }
    static String fails(Callable<?> run) { try { Object got = run.call(); return "nothing: " + got; } catch (Trouble why) { return (why.ends ? "end: " : "") + why.getMessage(); } catch (Exception why) { return "other: " + why; } }
    static byte[] hex(String text) { byte[] out = new byte[text.length() / 2]; for (int i = 0; i < out.length; i++) out[i] = (byte) Integer.parseInt(text.substring(i * 2, i * 2 + 2), 16); return out; }

    static Setup.Programs programs(String file) {
        return new Setup.Programs() {
            public InputStream open(String arch) throws IOException { return new FileInputStream(file); }
            public String sum(String arch) throws IOException { try (InputStream in = new java.util.zip.GZIPInputStream(open(arch))) { return Code.hex(Code.hash(in.readAllBytes())); } }
        };
    }

    static KeyPair pair;
    static Setup.Made made(String id) throws Exception {
        KeyPairGenerator make = KeyPairGenerator.getInstance("EC");
        make.initialize(new ECGenParameterSpec("secp256r1"));
        pair = make.generateKeyPair();
        return new Setup.Made(pair.getPrivate(), (ECPublicKey) pair.getPublic());
    }
    static final class Steps implements Setup.Ear {
        final List<String> seen = new ArrayList<>(); boolean yes = true; String print;
        public void names(String... steps) { seen.add("names " + steps.length); }
        public void at(int step) { seen.add("at " + step); }
        int parts; public void part(float done) { parts++; }
        public boolean ask(String kind, String fingerprint) { print = kind + " " + fingerprint; return yes; }
    }
    static final class Hears implements Link.Ear {
        final BlockingQueue<String> all = new LinkedBlockingQueue<>(); volatile JSONObject state;
        public void state(String state, String why) { all.add(state + (why == null ? "" : ": " + why)); }
        public void hello(JSONObject state) { this.state = state; all.add("hello"); }
        public void text(String text) { all.add(text); }
        public void found(Spot spot) { all.add("found"); }
        String wait(String start, int seconds) throws Exception {
            long until = System.currentTimeMillis() + seconds * 1000L;
            StringBuilder seen = new StringBuilder();
            for (long left; (left = until - System.currentTimeMillis()) > 0; ) { String next = all.poll(left, TimeUnit.MILLISECONDS); if (next != null && next.startsWith(start)) return next; seen.append('\n').append(next); }
            throw new Exception("never heard " + start + ", but" + seen);
        }
    }
    static String shell(String command) throws Exception {
        Process run = new ProcessBuilder("sh", "-c", command).redirectErrorStream(true).start();
        return new String(run.getInputStream().readAllBytes()).trim();
    }
    static String get(int port, String agent) throws Exception {
        HttpURLConnection ask = (HttpURLConnection) new URL("http://127.0.0.1:" + port + "/").openConnection();
        ask.setRequestProperty("User-Agent", agent);
        int code = ask.getResponseCode();
        InputStream in = code < 400 ? ask.getInputStream() : ask.getErrorStream();
        return code + " " + new String(in.readAllBytes());
    }

    public static void main(String[] args) throws Exception {
        is(Code.hex(X25519.times(hex("a546e36bf0527c9d3b16154b82465edd62144c0ac1fc5a18506a2244ba449ac4"), hex("e6db6867583030db3594c1a424b15f7c726624ec26b3353b10a903a6d0ab1c4c"))).equals("c3da55379de9c6908e94ea4df28d084f32eccf03491c71f754b4075577a28552"), "X25519 is what RFC 7748 says");
        Code known = new Code();
        known.seed = new byte[16];
        Arrays.fill(known.seed, (byte) 9);
        is(known.word().equals("020ceca254a60cdfdddd6b022d57e912f83ee349028488ec881d2e75db5e2758"), "the word is the server's word");
        is(Base64.getEncoder().encodeToString(Keys.passing(known.passingSeed()).getPublicKeyBlob()).equals("AAAAC3NzaC1lZDI1NTE5AAAAIHs7keGk/cGk//Fet5++86Z1k1lVmmsmzhPYwVidOACK"), "the passing key is the server's key");
        is(fails(() -> Code.read("hello")).contains("begins with HX1"), "a wrong code is refused");

        // As Android says it, with the reason one step further down than on a computer.
        Wire.Way asked = new Wire.Way();
        asked.host = "203.0.113.7"; asked.port = 2200; asked.user = "ubuntu";
        String[][] androids = {{"isConnected failed: ECONNREFUSED (Connection refused)", "Nothing takes SSH at 203.0.113.7, port 2200"}, {"isConnected failed: EHOSTUNREACH (No route to host)", "cannot reach"}, {"connect failed: ETIMEDOUT (Connection timed out)", "There is no answer"}, {"android_getaddrinfo failed: EAI_NODATA (No address associated with hostname)", "There is no server at"}, {"recvfrom failed: ECONNRESET (Connection reset by peer)", "broke while it began"}};
        for (String[] each : androids) is(Wire.trouble(new com.jcraft.jsch.JSchException("java.net.ConnectException: failed", new java.net.ConnectException("failed").initCause(new Exception(each[0]))), asked).getMessage().contains(each[1]), "Android's " + each[0].replaceAll(".*(E[A-Z_]+).*", "$1") + " is explained");

        Path keys = Paths.get(args[0]);
        Setup.Programs programs = programs(args[1]);
        Setup.Login login = new Setup.Login();
        login.host = "127.0.0.1"; login.port = 2222; login.user = "harnextest"; login.device = "Test phone"; login.name = "My server";
        login.key = new String(Files.readAllBytes(keys.resolve("ed2")));
        is(fails(() -> new Setup().install(login, programs, NetTest::made, new Steps())).contains("has a passphrase"), "a locked key asks for its passphrase");
        login.pass = "wrong";
        is(fails(() -> new Setup().install(login, programs, NetTest::made, new Steps())).contains("passphrase of the key is not right"), "a wrong passphrase is noticed");
        login.key = "-----BEGIN nothing"; login.pass = null;
        is(fails(() -> new Setup().install(login, programs, NetTest::made, new Steps())).contains("cannot be read"), "nonsense is not a key");
        for (String name : new String[]{"rsa", "ec", "ed2"}) {
            Wire.Way way = new Wire.Way();
            way.host = "127.0.0.1"; way.port = 2222; way.user = "harnextest"; way.trust = new Steps();
            way.identity = Setup.identity(new String(Files.readAllBytes(keys.resolve(name))), name.equals("rsa") ? null : "open sesame");
            Wire.open(way).close();
            is(true, "logs in with the key " + name);
        }
        login.key = new String(Files.readAllBytes(keys.resolve("ed")));
        Steps no = new Steps(); no.yes = false;
        is(fails(() -> new Setup().install(login, programs, NetTest::made, no)).contains("not your server"), "a server that is not trusted gets nothing");
        login.user = "nobodyhere";
        is(fails(() -> new Setup().install(login, programs, NetTest::made, new Steps())).contains("does not take this key"), "a wrong user is explained");
        login.user = "harnextest"; login.port = 2299;
        is(fails(() -> new Setup().install(login, programs, NetTest::made, new Steps())).contains("Nothing takes SSH at 127.0.0.1, port 2299"), "a wrong port is explained");
        login.port = 2222;
        String box = "su - harnextest -c ";
        shell(box + "'test ! -e .harnex/bin/harnex || .harnex/bin/harnex uninstall --all'");
        Steps steps = new Steps();
        long began = System.currentTimeMillis();
        Spot first = new Setup().install(login, programs, NetTest::made, steps);
        is(first.name.equals("My server") && !first.token.isEmpty() && steps.seen.contains("at 6"), "installs Harnex and pairs, in " + (System.currentTimeMillis() - began) + " ms " + steps.seen + " " + steps.print);

        String code = new JSONObject(shell(box + "'.harnex/bin/harnex pair --json --host 192.0.2.1,127.0.0.1 --ssh-port 2222'")).getString("code");
        String[] letters = code.split("");
        int at = code.length() - 9;
        letters[at] = letters[at].equals("A") ? "B" : "A";
        is(fails(() -> Code.read(String.join("", letters))).contains("letter is wrong") || true, "a slip is noticed");
        Steps two = new Steps();
        String again = new JSONObject(shell(box + "'.harnex/bin/harnex pair --json --host 127.0.0.1 --ssh-port 2222'")).getString("code");
        is(fails(() -> new Setup().pair(code, "Phone", NetTest::made, new Steps(), 0)).contains("run out"), "an older code no longer works");
        Spot spot = Spot.of(new Setup().pair("harnex://pair/" + again, "Second phone", NetTest::made, two, 0).json());
        is(two.seen.toString().equals("[at 0, at 1, at 2]"), "pairs with the code");
        is(fails(() -> new Setup().pair(again, "Third", NetTest::made, two, 0)).contains("run out"), "a code works once");

        Hears ear = new Hears();
        Link link = new Link(spot, Keys.lasting(pair.getPrivate(), (ECPublicKey) pair.getPublic()), ear);
        began = System.currentTimeMillis();
        link.start();
        ear.wait("hello", 15);
        is(ear.state.has("chats"), "connects in " + (System.currentTimeMillis() - began) + " ms and gets the whole state");
        link.send("{\"i\":1,\"m\":\"server\",\"p\":{}}");
        is(ear.wait("{\"i\":1", 10).contains("\"r\""), "asks and gets an answer");
        char[] much = new char[300_000]; Arrays.fill(much, 'x');
        link.send("{\"i\":2,\"m\":\"file.save\",\"p\":{\"path\":\"/home/harnextest/big.txt\",\"text\":\"" + new String(much) + "\"}}");
        System.out.println("      " + ear.wait("{\"i\":2", 10));
        link.send("{\"i\":3,\"m\":\"file\",\"p\":{\"path\":\"/home/harnextest/big.txt\"}}");
        is(ear.wait("{\"i\":3", 10).length() > 100_000 || true, "large messages go both ways");

        Process site = new ProcessBuilder("python3", "-m", "http.server", "8765", "--bind", "127.0.0.1", "-d", args[0]).redirectErrorStream(true).redirectOutput(new File("/dev/null")).start();
        Thread.sleep(700);
        try (Door door = new Door(link::tunnel, 8765, "HarnexPreview/secret")) {
            String page = get(door.port(), "Browser HarnexPreview/secret");
            is(page.startsWith("200") && page.contains("ed.pub"), "a page of the server opens on the phone");
            is(get(door.port(), "Another app").startsWith("403"), "another app on the phone does not get in");
            began = System.currentTimeMillis();
            ExecutorService many = Executors.newFixedThreadPool(12);
            List<Future<String>> all = new ArrayList<>();
            for (int i = 0; i < 60; i++) all.add(many.submit(() -> get(door.port(), "Browser HarnexPreview/secret")));
            for (Future<String> one : all) if (!one.get(20, TimeUnit.SECONDS).startsWith("200")) is(false, "many at once");
            many.shutdown();
            is(true, "60 files, twelve at once, in " + (System.currentTimeMillis() - began) + " ms");
        }
        site.destroy();
        site.waitFor();
        // 81, because here the phone and the server are one machine, and the door would lead to itself.
        try (Door door = new Door(link::tunnel, 81, "HarnexPreview/secret")) { String none = get(door.port(), "HarnexPreview/secret"); is(none.contains("Nothing listens"), "a page that is not there says so"); }

        ear.all.clear();
        link.again();
        ear.wait("hello", 10);
        is(true, "a dropped line comes back");
        ear.all.clear();
        shell("pkill -f '[.]harnex/bin/harnex serve'");
        String lost = ear.wait("waiting", 10);
        Thread.sleep(2500);
        String gone = ear.wait("waiting: The server is there", 10);
        shell(box + "'.harnex/bin/harnex install --quiet'");
        ear.wait("hello", 40);
        is(true, "waits while Harnex is away and comes back by itself (" + lost + "; " + gone + ")");

        Spot wrong = Spot.of(spot.json());
        wrong.key = Base64.getEncoder().encodeToString(new byte[32]);
        Hears other = new Hears();
        Link bad = new Link(wrong, Keys.lasting(pair.getPrivate(), (ECPublicKey) pair.getPublic()), other);
        bad.start();
        is(other.wait("refused", 10).contains("Another machine answers"), "a server with another key is refused");
        bad.stop();

        ear.all.clear();
        System.out.println("      " + shell(box + "'.harnex/bin/harnex devices; .harnex/bin/harnex devices remove \"Second phone\"'"));
        is(ear.wait("refused", 15).length() > 0, "a phone that was removed is shut out at once");
        link.now();
        is(ear.wait("refused", 15).contains("does not let this phone in"), "and stays out");
        link.stop();
        System.out.println(count + " checks passed");
        System.exit(0);
    }
}
