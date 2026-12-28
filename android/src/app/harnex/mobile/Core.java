package app.harnex.mobile;

import android.app.KeyguardManager;
import android.content.Context;
import android.content.SharedPreferences;
import android.net.ConnectivityManager;
import android.net.Network;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import app.harnex.mobile.net.Door;
import app.harnex.mobile.net.Link;
import app.harnex.mobile.net.Setup;
import app.harnex.mobile.net.Spot;
import app.harnex.mobile.net.Trouble;
import com.jcraft.jsch.Identity;
import java.io.BufferedInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.SynchronousQueue;
import java.util.concurrent.TimeUnit;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** The one thing in the app that lives longer than its screens: the servers, and the line to the one in use. */
final class Core {
    /** The screen, when there is one. It is called on any thread. */
    interface Face { void tell(String kind, String json); void busy(boolean busy); void wantsNotes(); }

    static final int NEWS = -7, STATE = -8, CLEAN = -9;
    private static Core one;
    static synchronized Core of(Context context) { return one == null ? one = new Core(context.getApplicationContext()) : one; }

    final Context context;
    final SharedPreferences set;
    final Notes notes;
    private final Vault vault;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final List<Spot> spots;
    private String active;
    private Link link;
    private String state = "off", why;
    private Face face;
    private boolean ready;
    private final Set<Object> screens = new HashSet<>();
    private long left = -1;
    /** The person has to show who they are first. */
    boolean locked;
    /** They only went to pick a file. */
    boolean excused;
    /** What a notification or another app wanted, until the screen can show it. */
    private JSONObject wish;
    private final Set<String> working = new HashSet<>();
    private final Map<Integer, Door> doors = new HashMap<>();
    final String secret = "HarnexPreview/" + Long.toHexString(new java.security.SecureRandom().nextLong());

    private Core(Context context) {
        this.context = context;
        set = context.getSharedPreferences("set", Context.MODE_PRIVATE);
        vault = new Vault(context);
        notes = new Notes(context);
        spots = vault.load();
        locked = set.getBoolean("lock", false);
        active = set.getString("active", null);
        if (spot(active) == null) active = spots.isEmpty() ? null : spots.get(0).id;
        ConnectivityManager net = context.getSystemService(ConnectivityManager.class);
        net.registerDefaultNetworkCallback(new ConnectivityManager.NetworkCallback() {
            private Network last;
            @Override public void onAvailable(Network now) {
                boolean other = last != null && !last.equals(now);
                last = now;
                Link mine;
                synchronized (Core.this) { mine = link; }
                // From Wi-Fi to mobile data, say: the old line is dead, though nothing says so.
                if (mine != null) { if (other) mine.again(); else mine.now(); }
            }
        });
    }

    // Servers ------------------------------------------------------------------------------

    synchronized Spot spot(String id) { for (Spot spot : spots) if (spot.id.equals(id)) return spot; return null; }
    synchronized List<Spot> spots() { return new ArrayList<>(spots); }
    synchronized String active() { return active; }

    private synchronized void keep() { vault.save(spots); set.edit().putString("active", active).apply(); }

    void open(String id) {
        synchronized (this) {
            if (spot(id) == null) return;
            if (id.equals(active) && link != null) return;
            active = id;
            keep();
        }
        hangUp();
        tell("phone", "null");
        connect();
    }

    void forget(String id) {
        boolean mine;
        synchronized (this) {
            Spot spot = spot(id);
            if (spot == null) return;
            mine = id.equals(active);
            spots.remove(spot);
            Vault.drop(spot.alias);
            if (mine) active = spots.isEmpty() ? null : spots.get(0).id;
            keep();
        }
        if (mine) hangUp();
        tell("phone", "null");
        if (mine) connect();
    }

    void change(String id, JSONObject more) {
        boolean again = false;
        synchronized (this) {
            Spot spot = spot(id);
            if (spot == null) return;
            String name = more.optString("name").trim(), host = more.optString("host").trim();
            if (!name.isEmpty()) spot.name = name;
            if (!host.isEmpty()) { spot.hosts = new String[]{host}; spot.good = host; again = id.equals(active); }
            keep();
        }
        tell("phone", "null");
        if (again) { hangUp(); connect(); }
    }

    // The line -----------------------------------------------------------------------------

    /** Starts the line to the server in use, unless there is one. */
    synchronized void connect() {
        Spot spot = spot(active);
        if (link != null || spot == null) return;
        Identity key = Vault.key(spot.alias);
        if (key == null) { status("refused", "The key of this phone is gone. Pair it with the server again."); return; }
        Link mine = new Link(spot, key, null);
        mine.hear(new Link.Ear() {
            private boolean old() { synchronized (Core.this) { return link != mine; } }
            @Override public void state(String state, String why) { if (!old()) status(state, why); }
            @Override public void hello(JSONObject state) { if (!old()) Core.this.hello(spot, mine, state); }
            @Override public void text(String text) { if (!old()) Core.this.text(spot, text); }
            @Override public void found(Spot spot) { keep(); }
        });
        link = mine;
        mine.start();
    }

    void hangUp() {
        Link old;
        synchronized (this) { old = link; link = null; working.clear(); for (Door door : doors.values()) door.close(); doors.clear(); state = "off"; why = null; }
        if (old != null) old.stop();
        busy();
    }

    void retry() { Link now; synchronized (this) { now = link; } if (now == null) connect(); else now.now(); }
    /** The page must not wait for the network, so somebody else writes. */
    private final java.util.concurrent.ExecutorService writer = java.util.concurrent.Executors.newSingleThreadExecutor();
    void send(String text) { Link now; synchronized (this) { now = link; } if (now != null && now.isOn()) writer.execute(() -> now.send(text)); }

    private void status(String state, String why) {
        String json;
        synchronized (this) { this.state = state; this.why = why; json = status(); }
        tell("link", json);
    }
    private String status() { try { return new JSONObject().put("state", state).putOpt("why", why).toString(); } catch (JSONException never) { throw new IllegalStateException(never); } }

    private void hello(Spot spot, Link mine, JSONObject whole) {
        synchronized (this) { state = "on"; why = null; }
        mine.send("{\"i\":" + NEWS + ",\"m\":\"news\",\"p\":{\"since\":" + spot.heard + "}}");
        if (!spot.before.isEmpty()) mine.send("{\"i\":" + CLEAN + ",\"m\":\"device.remove\",\"p\":{\"id\":" + JSONObject.quote(spot.before) + "}}");
        greet(whole);
    }
    private void greet(JSONObject whole) {
        JSONArray chats = whole.optJSONArray("chats");
        synchronized (working) { working.clear(); for (int i = 0; chats != null && i < chats.length(); i++) mood(chats.optJSONObject(i)); }
        busy();
        tell("hello", whole.toString());
        grant();
    }

    private void text(Spot spot, String text) {
        if (text.startsWith("{\"i\":-")) { answer(spot, text); return; }
        if (text.startsWith("{\"ev\":\"news\"")) {
            try { news(spot, new JSONObject(text).getJSONObject("news"), !isSeen()); keep(); } catch (JSONException odd) { return; }
        } else if (text.startsWith("{\"ev\":\"chat\"") || text.startsWith("{\"ev\":\"gone\"")) {
            try {
                JSONObject told = new JSONObject(text);
                synchronized (working) { if (told.has("chat") && told.opt("chat") instanceof JSONObject) mood(told.getJSONObject("chat")); else working.remove(told.optString("chat")); }
                busy();
            } catch (JSONException odd) { return; }
        }
        tell("text", JSONObject.quote(text));
    }

    /** What the app itself asked, not the page. */
    private void answer(Spot spot, String text) {
        try {
            JSONObject said = new JSONObject(text);
            switch (said.getInt("i")) {
                case NEWS: hear(spot, said.optJSONArray("r"), !isSeen()); break;
                case STATE: if (said.has("r")) greet(said.getJSONObject("r")); break;
                case CLEAN: synchronized (this) { spot.before = ""; } keep(); break;
                default:
            }
        } catch (JSONException odd) { /* Not for us. */ }
    }
    void hear(Spot spot, JSONArray all, boolean loud) {
        if (all == null || all.length() == 0) return;
        // The first time, what happened before this phone came is no news.
        boolean first = spot.heard == 0;
        for (int i = 0; i < all.length(); i++) news(spot, all.optJSONObject(i), loud && !first);
        keep();
    }
    private void news(Spot spot, JSONObject news, boolean loud) {
        if (news == null) return;
        synchronized (this) { if (news.optLong("at") <= spot.heard) return; spot.heard = news.optLong("at"); }
        if (loud) notes.news(spot, news, spots().size() > 1);
    }

    private void mood(JSONObject chat) { if (chat == null) return; if (chat.optString("mood").equals("working")) working.add(chat.optString("id")); else working.remove(chat.optString("id")); }
    int workers() { synchronized (working) { return working.size(); } }
    private void busy() {
        boolean busy = workers() > 0;
        Face now = face;
        if (now != null) { now.busy(busy); if (busy && isSeen()) now.wantsNotes(); }
        LinkService.changed(this);
    }

    // The screen ---------------------------------------------------------------------------

    void attach(Face face) { this.face = face; ready = false; }
    void detach(Face face) { if (this.face == face) { this.face = null; ready = false; } }
    private void tell(String kind, String json) { Face now = face; if (now != null && (ready || kind.equals("setup"))) now.tell(kind, json); }

    /** The page is there and listens. */
    void ready() {
        ready = true;
        if (spot(active()) == null) { grant(); return; }
        String now;
        boolean on;
        synchronized (this) { on = link != null && link.isOn(); now = on ? null : status(); }
        if (on) send("{\"i\":" + STATE + ",\"m\":\"state\",\"p\":{}}"); else tell("link", now);
        connect();
        grant();
    }

    boolean isSeen() { return !screens.isEmpty(); }
    /** One of the app's screens came to the front, or left it. */
    void seen(Object screen, boolean now) {
        boolean before = isSeen();
        if (now) screens.add(screen); else screens.remove(screen);
        if (isSeen() == before) return;
        main.removeCallbacks(rest);
        if (now) {
            if (set.getBoolean("lock", false) && !excused && left >= 0 && android.os.SystemClock.elapsedRealtime() - left > 60_000) locked = true;
            excused = false;
            notes.clear();
            LinkService.stop(context);
            connect();
            Link mine;
            synchronized (this) { mine = link; }
            if (mine != null && !mine.isOn()) mine.now();
        } else {
            left = android.os.SystemClock.elapsedRealtime();
            if (!LinkService.start(this)) main.postDelayed(rest, 45_000);
        }
        WatchJob.plan(this);
    }
    /** Nobody looks and nothing works, so the line would only cost battery. */
    private final Runnable rest = () -> { if (!isSeen() && !LinkService.runs()) hangUp(); };
    void restSoon() { main.removeCallbacks(rest); main.postDelayed(rest, 5_000); }

    void wish(JSONObject wish) {
        String spot = wish.optString("spot");
        synchronized (this) { this.wish = wish; }
        if (!spot.isEmpty() && !spot.equals(active())) open(spot); else grant();
    }
    private void grant() {
        JSONObject now;
        synchronized (this) {
            if (wish == null || !ready) return;
            // A code can be read before there is any server. The rest needs one.
            if (!wish.has("code") && !(state.equals("on") && link != null && link.isOn())) return;
            now = wish;
            wish = null;
        }
        tell("open", now.toString());
    }

    // Pairing ------------------------------------------------------------------------------

    private Setup setup;
    private SynchronousQueue<Boolean> answers;

    void pair(String code, String device) { meet((now, ear, maker) -> now.pair(code, device, maker, ear, 0)); }
    void setup(JSONObject ask) {
        Setup.Login login = new Setup.Login();
        login.host = ask.optString("host"); login.port = ask.optInt("port", 22); login.user = ask.optString("user"); login.name = ask.optString("name"); login.device = ask.optString("device");
        login.password = ask.has("password") ? ask.optString("password") : null;
        login.key = ask.has("key") ? ask.optString("key") : null;
        login.pass = ask.optString("pass");
        Setup.Programs programs = new Setup.Programs() {
            @Override public InputStream open(String arch) throws IOException { return context.getAssets().open("server/harnex-" + arch + ".bin"); }
            @Override public String sum(String arch) throws IOException { try { return carries().getJSONObject("sums").getString(arch); } catch (JSONException odd) { throw new IOException(odd); } }
        };
        meet((now, ear, maker) -> now.install(login, programs, maker, ear));
    }

    private interface Meeting { Spot go(Setup setup, Setup.Ear ear, Setup.Maker maker) throws Trouble; }
    private void meet(Meeting meeting) {
        cancel();
        Setup mine = new Setup();
        SynchronousQueue<Boolean> asks = new SynchronousQueue<>();
        synchronized (this) { setup = mine; answers = asks; }
        Setup.Ear ear = new Setup.Ear() {
            @Override public void names(String... steps) { step("names", "all", new JSONArray(java.util.Arrays.asList(steps))); }
            @Override public void at(int step) { step("at", "at", step); }
            @Override public void part(float done) { step("part", "done", Math.round(done * 100)); }
            @Override public boolean ask(String kind, String fingerprint) {
                step("trust", "fingerprint", fingerprint, "kind", kind);
                try { return Boolean.TRUE.equals(asks.poll(5, TimeUnit.MINUTES)); } catch (InterruptedException stop) { return false; }
            }
            private void step(String step, Object... more) { synchronized (Core.this) { if (setup != mine) return; } Core.this.step(step, more); }
        };
        new Thread(() -> {
            String alias = "harnex-" + Long.toHexString(new java.security.SecureRandom().nextLong());
            try {
                Spot spot = meeting.go(mine, ear, id -> Vault.make(alias));
                spot.alias = alias;
                synchronized (this) {
                    if (setup != mine) throw new Trouble("Stopped");
                    setup = null;
                    Spot old = spot(spot.id);
                    if (old != null) { spots.remove(old); spot.before = old.device; spot.heard = old.heard; Vault.drop(old.alias); }
                    spots.add(spot);
                    active = spot.id;
                    keep();
                }
                hangUp();
                step("done", "name", spot.name);
                tell("phone", "null");
                connect();
            } catch (Trouble | RuntimeException why) {
                Vault.drop(alias);
                synchronized (this) { if (setup != mine) return; setup = null; }
                step("failed", "why", why.getMessage());
            }
        }, "setup").start();
    }
    private void step(String step, Object... more) {
        try { JSONObject json = new JSONObject().put("step", step); for (int i = 0; i < more.length; i += 2) json.put((String) more[i], more[i + 1]); tell("setup", json.toString()); } catch (JSONException never) { throw new IllegalStateException(never); }
    }
    void answer(boolean yes) { SynchronousQueue<Boolean> now; synchronized (this) { now = answers; } answer(now, yes); }
    private static void answer(SynchronousQueue<Boolean> now, boolean yes) { if (now != null) try { now.offer(yes, 2, TimeUnit.SECONDS); } catch (InterruptedException stop) { Thread.currentThread().interrupt(); } }
    void cancel() {
        Setup now;
        SynchronousQueue<Boolean> asked;
        synchronized (this) { now = setup; asked = answers; setup = null; answers = null; }
        if (now != null) { now.stop(); new Thread(() -> answer(asked, false)).start(); }
    }

    // Pages of the server -------------------------------------------------------------------

    /** The port on this phone that leads to that port of the server. */
    synchronized int door(int port) throws IOException {
        Door door = doors.get(port);
        if (door == null) { door = new Door(far -> { Link now; synchronized (this) { now = link; } if (now == null) throw new IOException("There is no connection to the server right now"); return now.tunnel(far); }, port, secret); doors.put(port, door); }
        return door.port();
    }

    // What the page asks about the phone -----------------------------------------------------

    private JSONObject carries;
    private synchronized JSONObject carries() throws IOException, JSONException { if (carries == null) carries = new JSONObject(read(context.getAssets().open("server/about.json"))); return carries; }
    String phone(boolean allowed) {
        try {
            JSONArray list = new JSONArray();
            for (Spot spot : spots()) list.put(new JSONObject().put("id", spot.id).put("name", spot.name).put("host", spot.host()).put("user", spot.user));
            boolean quiet = set.getBoolean("quiet", true);
            return new JSONObject().put("version", context.getPackageManager().getPackageInfo(context.getPackageName(), 0).versionName).put("android", true).put("sdk", Build.VERSION.SDK_INT).put("model", model())
                .put("servers", list).put("active", active() == null ? JSONObject.NULL : active())
                .put("notify", new JSONObject().put("on", set.getBoolean("notes", true)).put("allowed", allowed).put("done", set.getBoolean("done", true)).put("asks", set.getBoolean("asks", true)).put("alerts", set.getBoolean("alerts", true)).put("quiet", quiet))
                .put("lock", set.getBoolean("lock", false)).put("canLock", context.getSystemService(KeyguardManager.class).isDeviceSecure()).put("awake", set.getBoolean("awake", false)).put("carries", carries()).toString();
        } catch (Exception why) { throw new IllegalStateException(why); }
    }
    private static String model() { String maker = Build.MANUFACTURER == null ? "" : Build.MANUFACTURER, model = Build.MODEL == null ? "Phone" : Build.MODEL; return model.toLowerCase(java.util.Locale.ROOT).startsWith(maker.toLowerCase(java.util.Locale.ROOT)) || maker.isEmpty() ? model : maker.substring(0, 1).toUpperCase(java.util.Locale.ROOT) + maker.substring(1) + " " + model; }

    static String read(InputStream from) throws IOException {
        try (InputStream in = from) {
            java.io.ByteArrayOutputStream all = new java.io.ByteArrayOutputStream();
            byte[] piece = new byte[16 * 1024];
            for (int count; (count = in.read(piece)) > 0; ) all.write(piece, 0, count);
            return all.toString("UTF-8");
        }
    }

    private InputStream program;
    private String programArch;
    private int programAt;
    /** A piece of the program for the server, for updating it. */
    synchronized String program(String arch, int from) {
        try {
            if (program == null || !arch.equals(programArch) || from != programAt) {
                if (program != null) program.close();
                program = new BufferedInputStream(new java.util.zip.GZIPInputStream(context.getAssets().open("server/harnex-" + arch + ".bin"), 64 * 1024));
                programArch = arch;
                programAt = 0;
                while (programAt < from) { long step = program.skip(from - programAt); if (step <= 0) return ""; programAt += (int) step; }
            }
            byte[] piece = new byte[512 * 1024];
            int size = 0;
            for (int count; size < piece.length && (count = program.read(piece, size, piece.length - size)) > 0; ) size += count;
            programAt += size;
            if (size < piece.length) { program.close(); program = null; }
            return android.util.Base64.encodeToString(piece, 0, size, android.util.Base64.NO_WRAP);
        } catch (IOException why) { program = null; return ""; }
    }
}
