package app.harnex.mobile.net;

import com.jcraft.jsch.Identity;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import org.json.JSONException;
import org.json.JSONObject;

/** Keeps the phone connected to one server, for as long as somebody wants that. */
public final class Link {
    public interface Ear {
        /** `connecting`, `on`, `waiting` or `refused`. */
        void state(String state, String why);
        /** Everything about the server, as it is right now. */
        void hello(JSONObject state);
        void text(String text);
        /** Another of its addresses worked. */
        void found(Spot spot);
    }

    private final Spot spot;
    private final Identity identity;
    private Ear ear;
    private final Object bell = new Object();
    private volatile boolean stopped, rung;
    private volatile Wire wire;
    private volatile Socket socket;
    private Thread thread;

    public Link(Spot spot, Identity identity, Ear ear) { this.spot = spot; this.identity = identity; this.ear = ear; }

    public void hear(Ear ear) { this.ear = ear; }

    public synchronized void start() {
        if (thread != null) return;
        thread = new Thread(this::run, "link");
        thread.setDaemon(true);
        thread.start();
    }

    /** Does not wait any longer, like when the network is back or the person pressed a key. */
    public void now() { synchronized (bell) { rung = true; bell.notifyAll(); } }

    /** The network changed. What was open is most likely dead, though nobody noticed yet. */
    public void again() { drop(); now(); }

    public void stop() { stopped = true; drop(); now(); }

    private void drop() {
        Wire old = wire;
        wire = null; socket = null;
        // Saying goodbye can take long on a dead line, so nobody waits for it.
        if (old != null) new Thread(old::close, "link-close").start();
    }

    public boolean send(String text) {
        Socket now = socket;
        if (now == null) return false;
        try { now.send(text); return true; } catch (IOException why) { drop(); return false; }
    }

    public boolean isOn() { return socket != null; }

    private void run() {
        int tries = 0;
        while (!stopped) {
            String why;
            boolean ends = false;
            long since = System.currentTimeMillis();
            try {
                ear.state("connecting", null);
                talk();
                why = "The connection broke";
            } catch (Trouble trouble) { why = trouble.getMessage(); ends = trouble.ends; }
            catch (IOException broke) { why = "The connection broke"; }
            catch (RuntimeException odd) { why = "The connection broke"; odd.printStackTrace(); }
            drop();
            if (stopped) break;
            if (System.currentTimeMillis() - since > 20_000) tries = 0;
            ear.state(ends ? "refused" : "waiting", why);
            synchronized (bell) {
                try { if (!rung) { if (ends) bell.wait(); else bell.wait(Math.min(30_000L, 700L << Math.min(tries, 6))); } } catch (InterruptedException stop) { return; }
                if (rung) tries = 0; else tries++;
                rung = false;
            }
        }
    }

    private void talk() throws Trouble, IOException {
        Wire now = reach(spot, identity);
        wire = now;
        try (Socket talk = greet(now, spot.port, new JSONObject().put("i", 0).put("m", "auth").put("p", new JSONObject().put("device", spot.device).put("token", spot.token)))) {
            String first = talk.read();
            JSONObject answer = first == null ? null : new JSONObject(first);
            if (answer == null) throw new IOException("closed");
            if (answer.has("e")) throw new Trouble(answer.getJSONObject("e").optString("message"), true);
            if (stopped || wire != now) return;
            socket = talk;
            ear.state("on", null);
            ear.hello(answer.getJSONObject("r").getJSONObject("state"));
            for (String text; (text = talk.read()) != null; ) {
                if (text.startsWith("{\"ev\":\"removed\"")) throw new Trouble("This phone was taken off the server.", true);
                ear.text(text);
            }
        } catch (JSONException why) { throw new Trouble("Harnex on the server speaks another language than this app. Update both."); } finally { now.close(); }
    }

    /** Tries each address. Only the right server can answer, whatever is at the others. */
    private Wire reach(Spot spot, Identity identity) throws Trouble {
        java.util.LinkedHashSet<String> hosts = new java.util.LinkedHashSet<>();
        if (!spot.good.isEmpty()) hosts.add(spot.good);
        hosts.addAll(java.util.Arrays.asList(spot.hosts));
        Trouble first = null;
        for (String host : hosts) {
            Wire.Way way = new Wire.Way();
            way.host = host; way.port = spot.ssh; way.user = spot.user; way.identity = identity; way.key = spot.key; way.keyKind = spot.keyKind;
            try { Wire open = Wire.open(way); if (!host.equals(spot.good)) { spot.good = host; ear.found(spot); } return open; } catch (Trouble why) { if (why.sure) throw why; if (first == null || first.ends) first = why; }
        }
        throw first == null ? new Trouble("This server has no address.", true) : first;
    }

    static Socket greet(Wire wire, int port, JSONObject words) throws Trouble, IOException {
        Wire.Stream stream;
        try { stream = wire.to(port); } catch (IOException why) { throw new Trouble("The server is there, but Harnex does not run on it. Log in there and run: harnex install"); }
        Socket socket = new Socket(stream);
        socket.send(words.toString());
        return socket;
    }

    /** A connection to a program on the server, through the same line. */
    public Wire.Stream tunnel(int port) throws IOException {
        Wire now = wire;
        if (now == null || socket == null) throw new IOException("There is no connection to the server right now");
        Wire.Stream stream = now.to(spot.port);
        stream.out.write(("GET /tunnel?port=" + port + " HTTP/1.1\r\nHost: harnex\r\nConnection: upgrade\r\nUpgrade: harnex-tunnel\r\nAuthorization: Bearer " + spot.device + "." + spot.token + "\r\n\r\n").getBytes(StandardCharsets.US_ASCII));
        stream.out.flush();
        String head = Socket.head(stream.in);
        if (head.contains(" 101 ")) return stream;
        stream.close();
        throw new IOException(head.contains(" 502 ") ? "Nothing listens on port " + port + " of the server" : "The server did not open port " + port);
    }
}
