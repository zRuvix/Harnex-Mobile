package app.harnex.mobile.net;

import com.jcraft.jsch.ChannelExec;
import com.jcraft.jsch.Identity;
import com.jcraft.jsch.JSch;
import com.jcraft.jsch.JSchException;
import com.jcraft.jsch.KeyPair;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.security.interfaces.ECPublicKey;
import java.security.PrivateKey;
import java.util.Base64;
import org.json.JSONException;
import org.json.JSONObject;

/** The first meeting of a phone and a server. */
public final class Setup {
    public interface Ear extends Wire.Trust { void names(String... steps); void at(int step); /** How much of the step is done, from 0 to 1. */ void part(float done); }
    /** Where the programs for the server are, packed with gzip, and the SHA-256 of what is in them. */
    public interface Programs { InputStream open(String arch) throws IOException; String sum(String arch) throws IOException; }
    /** Makes the lasting key of this phone for a server. */
    public interface Maker { Made make(String id) throws Exception; }
    public static final class Made {
        public final PrivateKey key; public final ECPublicKey open;
        public Made(PrivateKey key, ECPublicKey open) { this.key = key; this.open = open; }
    }

    private static final int PIECE = 256 * 1024;
    private volatile Wire wire;
    private volatile boolean stopped;
    /** How the server was reached, to do it again when the line breaks. */
    private Wire.Way way;
    public void stop() { stopped = true; Wire now = wire; if (now != null) new Thread(now::close).start(); }
    private void go() throws Trouble { if (stopped) throw new Trouble("Stopped", true); }

    /** With the code that `harnex pair` shows. */
    public Spot pair(String text, String device, Maker maker, Ear ear, int from) throws Trouble {
        Code code = Code.read(text);
        ear.at(from);
        Trouble first = null;
        for (String host : code.hosts) {
            go();
            Wire.Way way = new Wire.Way();
            way.host = host; way.port = code.ssh; way.user = code.user; way.keyKind = code.keyKind;
            way.key = Base64.getEncoder().encodeToString(code.key);
            way.identity = Keys.passing(code.passingSeed());
            try { wire = open(way, code.hosts.length == 1 ? 3 : 1); } catch (Trouble why) {
                if (why.sure) throw new Trouble("The code has run out, was used already, or a newer one was made. Make a new one with: harnex pair", true);
                if (first == null || first.ends) first = why;
                continue;
            }
            ear.at(from + 1);
            Spot spot = new Spot();
            spot.id = "s" + Code.hex(java.util.Arrays.copyOf(Code.hash(code.key, code.user.getBytes(StandardCharsets.UTF_8), String.valueOf(code.port).getBytes()), 6));
            spot.name = code.name; spot.user = code.user; spot.hosts = code.hosts; spot.good = host; spot.ssh = code.ssh; spot.port = code.port; spot.key = way.key; spot.keyKind = code.keyKind;
            ear.at(from + 2);
            try {
                Made mine = maker.make(spot.id);
                JSONObject words = new JSONObject().put("i", 0).put("m", "pair").put("p", new JSONObject().put("word", code.word()).put("name", device).put("key", Keys.line(mine.open)));
                try (Socket socket = Link.greet(wire, code.port, words)) {
                    String said = socket.read();
                    JSONObject answer = new JSONObject(said == null ? "{\"e\":{\"message\":\"The server closed the connection\"}}" : said);
                    if (answer.has("e")) throw new Trouble(answer.getJSONObject("e").optString("message"), true);
                    spot.device = answer.getJSONObject("r").getString("device");
                    spot.token = answer.getJSONObject("r").getString("token");
                }
                return spot;
            } catch (Trouble why) { throw why; } catch (IOException | JSONException why) { throw new Trouble("The connection broke while pairing. Make a new code and try again."); } catch (Exception why) { throw new Trouble("This phone could not make its key: " + why.getMessage()); } finally { wire.close(); }
        }
        throw first == null ? new Trouble("There is no address in this code.") : first;
    }

    public static final class Login {
        public String host, user, password, key, pass, name, device;
        public int port = 22;
    }

    /** Logs in as the person, puts Harnex on the server and pairs. What they logged in with is not kept. */
    public Spot install(Login login, Programs programs, Maker maker, Ear ear) throws Trouble {
        ear.names("Connecting to " + login.host, "Looking at the server", "Sending Harnex", "Installing it", "Finding it again", "Checking its key", "Pairing this phone");
        ear.at(0);
        way = new Wire.Way();
        way.host = login.host; way.port = login.port; way.user = login.user; way.trust = ear;
        if (login.key != null) way.identity = identity(login.key, login.pass); else way.password = login.password;
        wire = reach();
        // From here on only this very server will do, and nobody has to be asked again.
        way.key = wire.key;
        try {
            go();
            ear.at(1);
            Out about = again("uname -s; uname -m; if [ \"$(id -u)\" = 0 ]; then echo root; elif sudo -n true 2>/dev/null; then echo free; elif command -v sudo >/dev/null; then echo asks; else echo none; fi; df -Pk \"$HOME\" | awk 'END { print $4 }'; command -v gzip || echo no-gzip", null, 30_000);
            String[] lines = about.out.trim().split("\n");
            if (about.code != 0 || lines.length < 4) throw new Trouble("The server did not say what it is. " + about.last());
            if (!lines[0].trim().equals("Linux")) throw new Trouble("This server runs " + lines[0].trim() + ". Harnex needs Linux.", true);
            String arch = lines[1].trim().equals("arm64") ? "aarch64" : lines[1].trim();
            if (!arch.equals("x86_64") && !arch.equals("aarch64")) throw new Trouble("There is no Harnex for this processor (" + arch + ").", true);
            if (Long.parseLong(lines[3].trim()) < 200_000) throw new Trouble("The disk of the server is full. Harnex needs 200 MB.", true);
            if (about.out.contains("no-gzip")) throw new Trouble("gzip is missing on the server. Install it first.", true);
            go();
            ear.at(2);
            send(programs, arch, ear);
            go();
            ear.at(3);
            boolean asks = lines[2].trim().equals("asks") && login.password != null;
            // Doing it twice does no harm, so a line that breaks in the middle is no trouble.
            Out done = again("~/.harnex/bin/harnex.new install --quiet" + (asks ? " --password-first" : ""), asks ? (login.password + "\n").getBytes(StandardCharsets.UTF_8) : null, 900_000);
            if (done.code != 0) throw new Trouble("Installing did not work. " + done.last());
            go();
            for (int tries = 0; ; tries++) {
                Out shown = again("rm -rf ~/.harnex/bin/harnex.new ~/.harnex/bin/parts; ~/.harnex/bin/harnex pair --json --minutes 5 --ssh-port " + login.port + " --host " + quoted(login.host), null, 60_000);
                if (shown.code != 0) throw new Trouble("Harnex is installed, but made no code. " + shown.last());
                Wire first = wire;
                try {
                    Spot spot = pair(new JSONObject(shown.out.trim()).getString("code"), login.device, maker, ear, 4);
                    if (login.name != null && !login.name.trim().isEmpty()) spot.name = login.name.trim();
                    return spot;
                } catch (Trouble why) { if (why.ends || tries == 2) throw why; pause(1500L << tries); } finally { wire = first; }
            }
        } catch (IOException | JSONException | NumberFormatException why) { throw new Trouble("The connection broke while setting up. Trying again does no harm."); } finally { wire.close(); }
    }

    private Wire reach() throws Trouble { return open(way, 3); }
    /** Networks of phones come and go, so one failure is not the end. */
    private Wire open(Wire.Way way, int most) throws Trouble {
        for (int tries = 1; ; tries++) {
            go();
            try { return Wire.open(way); } catch (Trouble why) { if (why.ends || tries >= most) throw why; pause(700L << tries); }
        }
    }
    /** Runs something that may be done twice. When the line breaks, it logs in anew and does it once more. */
    private Out again(String command, byte[] in, int most) throws Trouble, IOException {
        for (int tries = 0; ; tries++) {
            try { if (!wire.isOpen()) { wire.close(); wire = reach(); } return run(command, in == null ? null : new java.io.ByteArrayInputStream(in), most); } catch (IOException broke) { if (tries == 3) throw broke; wire.close(); pause(700L << tries); }
        }
    }
    private void pause(long time) throws Trouble { try { Thread.sleep(time); } catch (InterruptedException stop) { Thread.currentThread().interrupt(); } go(); }

    /**
     * Puts the program on the server, piece by piece. The server says the SHA-256 of what arrived, and a piece
     * that is not whole goes again. When the line breaks, it goes on where it was.
     */
    private void send(Programs programs, String arch, Ear ear) throws Trouble, IOException {
        byte[] all;
        try (InputStream in = programs.open(arch)) { all = whole(in); }
        String parts = "~/.harnex/bin/parts", last = "";
        int count = (all.length + PIECE - 1) / PIECE, done = 0;
        for (int tries = 0; done < count; ) {
            byte[] piece = java.util.Arrays.copyOfRange(all, done * PIECE, Math.min(all.length, (done + 1) * PIECE));
            String name = parts + "/" + String.format(java.util.Locale.ROOT, "%04d", done), want = Code.hex(Code.hash(piece));
            // After two failures it goes as plain letters, in case something on the way does not like the bytes.
            boolean plain = tries >= 2;
            try {
                if (!wire.isOpen()) { wire.close(); wire = reach(); }
                Out got = run((done == 0 ? "umask 077; rm -rf " + parts + "; mkdir -p " + parts + " && " : "") + (plain ? "base64 -d" : "cat") + " > " + name + " && sha256sum < " + name, new java.io.ByteArrayInputStream(plain ? Base64.getEncoder().encode(piece) : piece), 120_000);
                if (got.code == 0 && got.out.startsWith(want)) { done++; tries = 0; ear.part((float) done / count); continue; }
                last = got.code == 0 ? "What arrived was not what was sent." : got.last();
            } catch (IOException broke) { last = "The connection broke again and again."; wire.close(); }
            if (++tries == 5) throw new Trouble("Harnex could not be sent whole to the server. " + last);
            pause(500L * tries);
        }
        String sum = programs.sum(arch), fresh = "~/.harnex/bin/harnex.new";
        Out made = again("cat " + parts + "/[0-9]* | gzip -dc > " + fresh + " && sha256sum < " + fresh + " && chmod 755 " + fresh + " && " + fresh + " --version", null, 120_000);
        if (!made.out.startsWith(sum)) throw new Trouble("Harnex did not arrive whole on the server. " + made.last());
        if (made.code != 0 || !made.out.contains("\nharnex ")) throw new Trouble("Harnex does not run on this server. " + made.last());
    }
    private static byte[] whole(InputStream in) throws IOException { ByteArrayOutputStream all = new ByteArrayOutputStream(); byte[] piece = new byte[32 * 1024]; for (int count; (count = in.read(piece)) > 0; ) all.write(piece, 0, count); return all.toByteArray(); }

    private static String quoted(String text) { return "'" + text.replace("'", "'\\''") + "'"; }

    static Identity identity(String key, String pass) throws Trouble {
        try {
            JSch ssh = new JSch();
            KeyPair pair = KeyPair.load(ssh, key.trim().concat("\n").replace("\r", "").getBytes(StandardCharsets.UTF_8), null);
            if (pair.isEncrypted() && !pair.decrypt(pass == null ? "" : pass)) throw new Trouble(pass == null || pass.isEmpty() ? "This key has a passphrase. Write it in too." : "The passphrase of the key is not right.", true);
            byte[] blob = pair.getPublicKeyBlob();
            if (blob == null) throw new Trouble("This key cannot be read. Choose the private one, the file without .pub.", true);
            String kind = new String(new Blob(blob).next(), StandardCharsets.UTF_8);
            return new Identity() {
                @Override public boolean setPassphrase(byte[] words) { return true; }
                @Override public byte[] getPublicKeyBlob() { return blob; }
                @Override public byte[] getSignature(byte[] data) { return pair.getSignature(data); }
                @Override public byte[] getSignature(byte[] data, String how) { return pair.getSignature(data, how); }
                @Override public String getAlgName() { return kind; }
                @Override public String getName() { return "yours"; }
                @Override public boolean isEncrypted() { return false; }
                @Override public void clear() { pair.dispose(); }
            };
        } catch (JSchException | RuntimeException why) { throw new Trouble("This key cannot be read. Choose the private one, the file without .pub.", true); }
    }

    private static final class Out {
        int code; String out = "", wrong = "";
        String last() { String all = (wrong.trim().isEmpty() ? out : wrong).trim(); return all.length() > 400 ? all.substring(all.length() - 400) : all; }
    }
    private Out run(String command, InputStream in, int most) throws IOException, Trouble {
        try {
            ChannelExec exec = (ChannelExec) wire.session.openChannel("exec");
            exec.setCommand("sh -c " + quoted(command));
            ByteArrayOutputStream wrong = new ByteArrayOutputStream(), all = new ByteArrayOutputStream();
            exec.setErrStream(wrong);
            InputStream out = exec.getInputStream();
            OutputStream into = in == null ? null : exec.getOutputStream();
            exec.connect(15_000);
            if (into != null) { byte[] piece = new byte[32 * 1024]; for (int count; (count = in.read(piece)) > 0; ) { go(); into.write(piece, 0, count); } into.close(); }
            long until = System.currentTimeMillis() + most;
            byte[] piece = new byte[8192];
            while (true) {
                while (out.available() > 0) { int count = out.read(piece); if (count < 0) break; all.write(piece, 0, count); }
                if (exec.isClosed() && out.available() == 0) break;
                go();
                if (!wire.isOpen()) throw new IOException("gone");
                if (System.currentTimeMillis() > until) throw new Trouble("The server took too long.");
                try { Thread.sleep(40); } catch (InterruptedException stop) { throw new IOException(stop); }
            }
            Out result = new Out();
            result.code = exec.getExitStatus();
            if (result.code == -1 && !wire.isOpen()) throw new IOException("gone"); result.out = all.toString("UTF-8"); result.wrong = wrong.toString("UTF-8");
            exec.disconnect();
            return result;
        } catch (JSchException why) { throw new IOException(why); }
    }
}
