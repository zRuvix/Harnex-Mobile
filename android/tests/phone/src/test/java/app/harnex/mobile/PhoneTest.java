package app.harnex.mobile;

import static org.robolectric.Shadows.shadowOf;

import android.app.Notification;
import android.app.NotificationManager;
import android.content.ContentProvider;
import android.app.job.JobParameters;
import android.content.Intent;
import android.net.Uri;
import android.os.Looper;
import android.webkit.WebResourceResponse;
import com.sun.net.httpserver.HttpExchange;
import com.sun.net.httpserver.HttpServer;
import java.io.IOException;
import java.io.InputStream;
import java.lang.reflect.Method;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import java.security.Key;
import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.KeyStoreSpi;
import java.security.Provider;
import java.security.Security;
import java.security.cert.Certificate;
import java.time.Duration;
import java.util.*;
import java.util.concurrent.*;
import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.Robolectric;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.android.controller.ActivityController;
import org.robolectric.annotation.Config;

/**
 * The whole Android side on a simulated Android 14, with a real browser in place of its WebView: the
 * browser loads the pages from here, and what they ask of the phone goes to the real classes.
 * It runs until somebody opens /__/end. `tests/phone.mjs` is the one who presses the buttons.
 */
@RunWith(RobolectricTestRunner.class)
@Config(sdk = 34)
public class PhoneTest {
    private final BlockingQueue<String> said = new LinkedBlockingQueue<>();
    private volatile boolean end;
    private final Queue<FutureTask<?>> todo = new ConcurrentLinkedQueue<>();
    private <T> T onMain(Callable<T> run) throws Exception { FutureTask<T> task = new FutureTask<>(run); todo.add(task); return task.get(60, TimeUnit.SECONDS); }

    @Test public void phone() throws Exception {
        Security.addProvider(new FakeStore());
        ActivityController<MainActivity> control = Robolectric.buildActivity(MainActivity.class).setup();
        MainActivity screen = control.get();
        // There is no surface here to draw the opening on, so the pages begin without it.
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(700));
        final ContentProvider shared = Robolectric.setupContentProvider(Shared.class);
        Bridge bridge = new Bridge(screen);
        Core core = Core.of(screen);
        core.attach(new Core.Face() {
            @Override public void tell(String kind, String json) { screen.tell(kind, json); said.add("[\"" + kind + "\"," + json + "]"); }
            @Override public void busy(boolean busy) { screen.busy(busy); }
            @Override public void wantsNotes() { screen.wantsNotes(); }
        });
        Map<String, Method> methods = new HashMap<>();
        StringBuilder script = new StringBuilder("window.HarnexNative={");
        for (Method method : Bridge.class.getDeclaredMethods()) if (method.isAnnotationPresent(android.webkit.JavascriptInterface.class)) {
            methods.put(method.getName(), method);
            script.append(method.getName()).append("(...a){const x=new XMLHttpRequest();x.open('POST','/__/call/").append(method.getName()).append("',false);x.send(JSON.stringify(a));if(x.status!==200)throw new Error(x.responseText);return JSON.parse(x.responseText)[0]},");
        }
        script.append("};(async()=>{for(;;)try{for(const[k,d]of await(await fetch('/__/said')).json())window.harnexOn?.(k,d)}catch{await new Promise(r=>setTimeout(r,200))}})()");

        HttpServer server = HttpServer.create(new InetSocketAddress("127.0.0.1", Integer.getInteger("port", 8470)), 0);
        server.setExecutor(Executors.newCachedThreadPool());
        server.createContext("/__/", ask -> {
            try {
                String[] path = ask.getRequestURI().getPath().split("/");
                String body = new String(ask.getRequestBody().readAllBytes(), StandardCharsets.UTF_8), answer = "null";
                switch (path[2]) {
                    case "bridge.js": send(ask, 200, "text/javascript", script.toString()); return;
                    case "said": {
                        List<String> all = new ArrayList<>();
                        String first = said.poll(2, TimeUnit.SECONDS);
                        if (first != null) { all.add(first); said.drainTo(all); }
                        answer = "[" + String.join(",", all) + "]";
                        break;
                    }
                    case "call": {
                        Method method = methods.get(path[3]);
                        JSONArray given = new JSONArray(body);
                        Class<?>[] kinds = method.getParameterTypes();
                        Object[] args = new Object[kinds.length];
                        for (int i = 0; i < args.length; i++) args[i] = kinds[i] == int.class ? given.getInt(i) : kinds[i] == boolean.class ? given.getBoolean(i) : given.getString(i);
                        answer = new JSONArray().put(method.invoke(bridge, args)).toString();
                        break;
                    }
                    case "away": onMain(() -> { control.pause().stop(); return null; }); break;
                    case "here": onMain(() -> { control.restart().resume(); return null; }); break;
                    case "press": onMain(() -> { control.newIntent(new Intent("open").setData(Uri.parse(body))); return null; }); break;
                    case "link": onMain(() -> { control.newIntent(new Intent(Intent.ACTION_VIEW).setData(Uri.parse(body))); return null; }); break;
                    case "share": onMain(() -> { control.newIntent(new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, body)); return null; }); break;
                    case "allow": onMain(() -> { shadowOf(screen.getSystemService(NotificationManager.class)).setNotificationsEnabled(body.equals("yes")); return null; }); break;
                    case "watch": onMain(() -> { WatchJob job = Robolectric.setupService(WatchJob.class); job.onStartJob(null); return null; }); break;
                    case "notes": answer = onMain(() -> { JSONArray all = new JSONArray(); for (Notification note : shadowOf(screen.getSystemService(NotificationManager.class)).getAllNotifications()) all.put(note.getChannelId() + ": " + note.extras.getCharSequence("android.title") + ": " + note.extras.getCharSequence("android.text")); return all.toString(); }); break;
                    // Every key of the notifications, and pressing one: `{"key":"Yes","words":"…"}`.
                    case "keys": answer = onMain(() -> { JSONArray all = new JSONArray(); for (Notification note : shadowOf(screen.getSystemService(NotificationManager.class)).getAllNotifications()) if (note.actions != null) for (Notification.Action key : note.actions) all.put(key.title + (key.getRemoteInputs() == null ? "" : " (words)")); return all.toString(); }); break;
                    case "key": onMain(() -> {
                        JSONObject press = new JSONObject(body);
                        for (Notification note : shadowOf(screen.getSystemService(NotificationManager.class)).getAllNotifications()) if (note.actions != null) for (Notification.Action key : note.actions) if (key.title.toString().equals(press.getString("key"))) {
                            Intent more = new Intent();
                            if (key.getRemoteInputs() != null) { android.os.Bundle said = new android.os.Bundle(); said.putCharSequence(key.getRemoteInputs()[0].getResultKey(), press.optString("words")); android.app.RemoteInput.addResultsToIntent(key.getRemoteInputs(), more, said); }
                            key.actionIntent.send(screen, 0, more);
                            return null;
                        }
                        throw new IllegalStateException("There is no such key");
                    }); break;
                    case "locked": onMain(() -> { shadowOf(screen.getSystemService(android.app.KeyguardManager.class)).setIsDeviceLocked(body.equals("yes")); return null; }); break;
                    // What another app gets that a file was shared with.
                    case "shared": answer = onMain(() -> {
                        for (Intent next; (next = shadowOf(screen).getNextStartedActivity()) != null; ) if (Intent.ACTION_CHOOSER.equals(next.getAction())) {
                            Intent send = next.getParcelableExtra(Intent.EXTRA_INTENT);
                            Uri uri = send.getParcelableExtra(Intent.EXTRA_STREAM);
                            ContentProvider files = shared;
                            android.database.Cursor row = files.query(uri, null, null, null, null);
                            row.moveToFirst();
                            try (java.io.InputStream in = new android.os.ParcelFileDescriptor.AutoCloseInputStream(files.openFile(uri, "r"))) {
                                String refused = "no";
                                try { files.openFile(uri, "rw"); } catch (java.io.FileNotFoundException no) { refused = "yes"; }
                                return new JSONObject().put("name", row.getString(0)).put("size", row.getLong(1)).put("type", send.getType()).put("text", Core.read(in)).put("readOnly", refused).put("grant", (send.getFlags() & Intent.FLAG_GRANT_READ_URI_PERMISSION) != 0).toString();
                            }
                        }
                        return "null";
                    }); break;
                    case "started": answer = onMain(() -> { Intent next = shadowOf(screen).getNextStartedActivity(); return next == null ? "null" : JSONObject.quote(next.getComponent() == null ? next.toUri(0) : next.getComponent().getShortClassName() + " " + next.getExtras().get("port")); }); break;
                    case "door": answer = String.valueOf(core.door(Integer.parseInt(body))); break;
                    case "secret": answer = JSONObject.quote(core.secret); break;
                    case "state": answer = JSONObject.quote("seen " + core.isSeen() + ", " + core.workers() + " work"); break;
                    case "secure": onMain(() -> { shadowOf(screen.getSystemService(android.app.KeyguardManager.class)).setIsDeviceSecure(true); return null; }); break;
                    // Android's own dialog cannot be pressed here, so this says what it would have said.
                    case "prove": onMain(() -> { Method known = MainActivity.class.getDeclaredMethod("known", boolean.class); known.setAccessible(true); known.invoke(screen, body.equals("yes")); return null; }); break;
                    case "lock": answer = JSONObject.quote("locked " + core.locked + ", set " + core.set.getBoolean("lock", false) + ", page " + (screen.page().getVisibility() == android.view.View.VISIBLE ? "shown" : "hidden") + ", secure " + ((screen.getWindow().getAttributes().flags & android.view.WindowManager.LayoutParams.FLAG_SECURE) != 0)); break;
                    case "later": onMain(() -> { shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(Integer.parseInt(body))); return null; }); break;
                    case "service": answer = String.valueOf(LinkService.runs()); break;
                    case "end": end = true; break;
                    default: answer = "\"?\"";
                }
                send(ask, 200, "application/json", answer);
            } catch (Throwable why) { why.printStackTrace(); send(ask, 500, "text/plain", String.valueOf(why.getCause() == null ? why : why.getCause())); }
        });
        server.createContext("/", ask -> {
            WebResourceResponse file = screen.answer(Uri.parse(MainActivity.HOME + ask.getRequestURI().getPath().substring(1)));
            byte[] all = file.getData().readAllBytes();
            if (ask.getRequestURI().getPath().equals("/index.html")) all = new String(all, StandardCharsets.UTF_8).replace("<head>", "<head><script src=\"/__/bridge.js\"></script>").getBytes(StandardCharsets.UTF_8);
            for (Map.Entry<String, String> head : file.getResponseHeaders().entrySet()) ask.getResponseHeaders().set(head.getKey(), head.getValue());
            ask.getResponseHeaders().set("Content-Type", file.getMimeType());
            ask.sendResponseHeaders(file.getStatusCode(), all.length == 0 ? -1 : all.length);
            ask.getResponseBody().write(all);
            ask.close();
        });
        server.start();
        System.out.println("PHONE READY");
        while (!end) {
            for (FutureTask<?> task; (task = todo.poll()) != null; ) task.run();
            shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(15));
            Thread.sleep(10);
        }
        server.stop(0);
        control.pause().stop().destroy();
    }

    private static void send(HttpExchange ask, int code, String kind, String text) throws IOException {
        byte[] all = text.getBytes(StandardCharsets.UTF_8);
        ask.getResponseHeaders().set("Content-Type", kind + "; charset=utf-8");
        ask.sendResponseHeaders(code, all.length);
        ask.getResponseBody().write(all);
        ask.close();
    }

    /** Android's keystore, as far as the app uses it. The simulated phone has none. */
    public static final class FakeStore extends Provider {
        static final Map<String, Object> KEPT = new ConcurrentHashMap<>();
        public FakeStore() {
            super("AndroidKeyStore", "1", "for tests");
            put("KeyStore.AndroidKeyStore", Store.class.getName());
            put("KeyPairGenerator.EC", Pairs.class.getName());
            put("KeyGenerator.AES", Aes.class.getName());
        }
        public static final class Pairs extends java.security.KeyPairGeneratorSpi {
            private String alias;
            @Override public void initialize(int size, java.security.SecureRandom random) {}
            @Override public void initialize(java.security.spec.AlgorithmParameterSpec spec, java.security.SecureRandom random) { alias = ((android.security.keystore.KeyGenParameterSpec) spec).getKeystoreAlias(); }
            @Override public KeyPair generateKeyPair() {
                try { KeyPairGenerator make = KeyPairGenerator.getInstance("EC", "BC"); make.initialize(new java.security.spec.ECGenParameterSpec("secp256r1")); KeyPair pair = make.generateKeyPair(); KEPT.put(alias, pair); return pair; } catch (Exception why) { throw new IllegalStateException(why); }
            }
        }
        public static final class Aes extends javax.crypto.KeyGeneratorSpi {
            private String alias;
            @Override protected void engineInit(java.security.SecureRandom random) {}
            @Override protected void engineInit(int size, java.security.SecureRandom random) {}
            @Override protected void engineInit(java.security.spec.AlgorithmParameterSpec spec, java.security.SecureRandom random) { alias = ((android.security.keystore.KeyGenParameterSpec) spec).getKeystoreAlias(); }
            @Override protected javax.crypto.SecretKey engineGenerateKey() { byte[] key = new byte[32]; new java.security.SecureRandom().nextBytes(key); javax.crypto.SecretKey made = new javax.crypto.spec.SecretKeySpec(key, "AES"); KEPT.put(alias, made); return made; }
        }
        public static final class Store extends KeyStoreSpi {
            @Override public Key engineGetKey(String alias, char[] word) { Object kept = KEPT.get(alias); return kept instanceof KeyPair ? ((KeyPair) kept).getPrivate() : (Key) kept; }
            @Override public Certificate engineGetCertificate(String alias) {
                KeyPair pair = (KeyPair) KEPT.get(alias);
                return new Certificate("X.509") {
                    @Override public byte[] getEncoded() { return new byte[0]; }
                    @Override public void verify(java.security.PublicKey key) {}
                    @Override public void verify(java.security.PublicKey key, String provider) {}
                    @Override public String toString() { return alias; }
                    @Override public java.security.PublicKey getPublicKey() { return pair.getPublic(); }
                };
            }
            @Override public Certificate[] engineGetCertificateChain(String alias) { return null; }
            @Override public Date engineGetCreationDate(String alias) { return new Date(); }
            @Override public void engineSetKeyEntry(String alias, Key key, char[] word, Certificate[] chain) {}
            @Override public void engineSetKeyEntry(String alias, byte[] key, Certificate[] chain) {}
            @Override public void engineSetCertificateEntry(String alias, Certificate certificate) {}
            @Override public void engineDeleteEntry(String alias) { KEPT.remove(alias); }
            @Override public Enumeration<String> engineAliases() { return Collections.enumeration(KEPT.keySet()); }
            @Override public boolean engineContainsAlias(String alias) { return KEPT.containsKey(alias); }
            @Override public int engineSize() { return KEPT.size(); }
            @Override public boolean engineIsKeyEntry(String alias) { return true; }
            @Override public boolean engineIsCertificateEntry(String alias) { return false; }
            @Override public String engineGetCertificateAlias(Certificate certificate) { return null; }
            @Override public void engineStore(java.io.OutputStream out, char[] word) {}
            @Override public void engineLoad(InputStream in, char[] word) {}
        }
    }
}
