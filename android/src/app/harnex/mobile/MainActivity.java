package app.harnex.mobile;

import android.Manifest;
import android.annotation.SuppressLint;
import android.app.Activity;
import android.app.AlertDialog;
import android.app.KeyguardManager;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.graphics.Color;
import android.graphics.Insets;
import android.hardware.biometrics.BiometricManager;
import android.hardware.biometrics.BiometricPrompt;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.CancellationSignal;
import android.provider.Settings;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.webkit.ConsoleMessage;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.io.IOException;
import java.io.InputStream;
import java.util.HashMap;
import java.util.Map;
import org.json.JSONException;
import org.json.JSONObject;

/** The app's one screen. Its pages are the web app in the package; nothing of them comes from the internet. */
public final class MainActivity extends Activity implements Core.Face {
    static final String HOME = "https://appassets.androidplatform.net/";
    private static final int FILES = 1, UNLOCK = 2, NOTES = 3, OLDEST_WEBVIEW = 105;
    private Core core;
    private FrameLayout root;
    private Page page;
    private View cover;
    private ValueCallback<Uri[]> files;
    private boolean asking, busy, started;
    private Splash splash;
    /** What to do when the person has shown who they are. */
    private Runnable then;

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        core = Core.of(this);
        root = new FrameLayout(this);
        setContentView(root);
        edges();
        Trap.set(this);
        secure();
        boolean fresh = saved == null;
        splash = Splash.over(this, new Splash.Stage() {
            @Override public void begin() { pages(fresh); }
            @Override public void behind(float scale) { View seen = cover != null ? cover : page; if (seen != null) { seen.setScaleX(scale); seen.setScaleY(scale); } }
            @Override public void end() { behind(1); black(); if (splash != null) root.removeView(splash); splash = null; }
        });
        if (splash == null) { black(); pages(fresh); } else { splash.take(this); root.addView(splash, new FrameLayout.LayoutParams(-1, -1)); }
    }
    private void black() { root.setBackgroundColor(Color.BLACK); getWindow().setBackgroundDrawable(new android.graphics.drawable.ColorDrawable(Color.BLACK)); }

    /** Makes the pages. This takes the phone a moment, so the opening is on the screen before it. */
    private void pages(boolean fresh) {
        if (isDestroyed()) return;
        String old = oldWebView();
        if (old != null) { note("Android System WebView is too old", "Harnex needs version " + OLDEST_WEBVIEW + " or newer to draw its pages. This phone has " + old + ". Update it in the Play Store, then open Harnex again.", "Open the Play Store", () -> Bridge.browse(this, Uri.parse("https://play.google.com/store/apps/details?id=com.google.android.webview"))); return; }
        try { page = new Page(this, text -> tell("keys", JSONObject.quote(text))); } catch (RuntimeException none) { note("Android System WebView is missing", "Harnex draws its pages with it. Turn it on in Android's settings under Apps, or install it from the Play Store, then open Harnex again.", null, null); return; }
        prepare();
        root.addView(page, 0, new FrameLayout.LayoutParams(-1, -1));
        core.attach(this);
        take(getIntent());
        if (fresh) Trap.show(this);
        page.loadUrl(HOME + "index.html");
        if (core.locked) { cover(); if (started) unlock(); }
    }

    @SuppressLint({"SetJavaScriptEnabled", "AddJavascriptInterface"})
    private void prepare() {
        WebSettings set = page.getSettings();
        set.setJavaScriptEnabled(true);
        set.setDomStorageEnabled(true);
        set.setAllowFileAccess(false);
        set.setAllowContentAccess(false);
        set.setGeolocationEnabled(false);
        set.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        set.setSupportZoom(false);
        page.setBackgroundColor(Color.BLACK);
        page.setOverScrollMode(View.OVER_SCROLL_NEVER);
        page.setVerticalScrollBarEnabled(false);
        page.setHorizontalScrollBarEnabled(false);
        page.addJavascriptInterface(new Bridge(this), "HarnexNative");
        page.setWebViewClient(new WebViewClient() {
            @Override public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest ask) { return answer(ask.getUrl()); }
            /** The page itself never goes anywhere else. */
            @Override public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest ask) { if (ask.getUrl().toString().startsWith(HOME)) return false; Bridge.browse(MainActivity.this, ask.getUrl()); return true; }
            @Override public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail why) { root.removeView(page); page.destroy(); page = null; recreate(); return true; }
        });
        page.setWebChromeClient(new WebChromeClient() {
            @Override public boolean onConsoleMessage(ConsoleMessage said) { if (said.messageLevel() == ConsoleMessage.MessageLevel.ERROR) android.util.Log.e("Harnex", said.message() + " " + said.sourceId() + ":" + said.lineNumber()); return true; }
            @Override public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> back, FileChooserParams want) {
                if (files != null) files.onReceiveValue(null);
                files = back;
                String[] kinds = want.getAcceptTypes();
                boolean pictures = kinds.length > 0 && kinds[0].startsWith("image/");
                Intent pick = new Intent(Intent.ACTION_GET_CONTENT).addCategory(Intent.CATEGORY_OPENABLE).setType(pictures ? "image/*" : "*/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE, want.getMode() == FileChooserParams.MODE_OPEN_MULTIPLE);
                core.excused = true;
                try { startActivityForResult(pick, FILES); } catch (RuntimeException none) { files = null; core.excused = false; return false; }
                return true;
            }
        });
    }

    private static final Map<String, String> KINDS = new HashMap<>();
    static { String[][] all = {{"html", "text/html"}, {"js", "text/javascript"}, {"css", "text/css"}, {"woff2", "font/woff2"}, {"svg", "image/svg+xml"}, {"png", "image/png"}, {"json", "application/json"}, {"txt", "text/plain"}}; for (String[] one : all) KINDS.put(one[0], one[1]); }
    /** Only what is in the package. Everything else is refused, so nothing can be loaded from outside. */
    WebResourceResponse answer(Uri from) {
        String path = from.getPath() == null ? "" : from.getPath().substring(1);
        Map<String, String> heads = new HashMap<>();
        heads.put("Content-Security-Policy", "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self'; connect-src 'self'; worker-src 'self'; base-uri 'none'; form-action 'none'");
        heads.put("X-Content-Type-Options", "nosniff");
        if (from.toString().startsWith(HOME) && !path.contains("..")) try {
            InputStream file = getAssets().open("app/" + path);
            String kind = KINDS.get(path.substring(path.lastIndexOf('.') + 1));
            heads.put("Cache-Control", "no-cache");
            return new WebResourceResponse(kind == null ? "application/octet-stream" : kind, kind == null || kind.startsWith("text/") || kind.contains("json") ? "utf-8" : null, 200, "OK", heads, file);
        } catch (IOException none) { /* Not there. */ }
        return new WebResourceResponse("text/plain", "utf-8", 404, "Not found", heads, new java.io.ByteArrayInputStream(new byte[0]));
    }

    private static String oldWebView() {
        android.content.pm.PackageInfo about = WebView.getCurrentWebViewPackage();
        if (about == null || about.versionName == null) return null;
        try { return Integer.parseInt(about.versionName.split("\\.")[0]) < OLDEST_WEBVIEW ? about.versionName.split("\\.")[0] : null; } catch (NumberFormatException odd) { return null; }
    }

    // Between the page and the phone ------------------------------------------------------------

    Page page() { return page; }
    void pageReady() { insets(); core.ready(); if (splash != null) splash.ready(); }

    private final StringBuilder said = new StringBuilder();
    /** Many small things at once go over together. */
    @Override public void tell(String kind, String json) {
        synchronized (said) {
            boolean first = said.length() == 0;
            said.append("harnexOn('").append(kind).append("',").append(json).append(");");
            if (first) runOnUiThread(this::say);
        }
    }
    private void say() {
        String all;
        synchronized (said) { all = said.toString(); said.setLength(0); }
        if (page != null && !all.isEmpty()) page.evaluateJavascript(all, null);
    }
    @Override public void busy(boolean busy) { runOnUiThread(() -> { this.busy = busy; keepAwake(); }); }
    void keepAwake() { if (busy && core.set.getBoolean("awake", false)) getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON); else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON); }

    // Edges and the keyboard ----------------------------------------------------------------------

    private int top, bottom;
    private void edges() {
        getWindow().setStatusBarColor(Color.TRANSPARENT);
        getWindow().setNavigationBarColor(Color.TRANSPARENT);
        if (Build.VERSION.SDK_INT >= 29) getWindow().setNavigationBarContrastEnforced(false);
        if (Build.VERSION.SDK_INT >= 30) getWindow().setDecorFitsSystemWindows(false);
        else root.setSystemUiVisibility(View.SYSTEM_UI_FLAG_LAYOUT_STABLE | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
        root.setOnApplyWindowInsetsListener((view, all) -> {
            int left, right, keys;
            if (Build.VERSION.SDK_INT >= 30) {
                Insets bars = all.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
                left = bars.left; right = bars.right; top = bars.top; bottom = bars.bottom;
                keys = all.getInsets(WindowInsets.Type.ime()).bottom;
            } else {
                left = all.getSystemWindowInsetLeft(); right = all.getSystemWindowInsetRight(); top = all.getSystemWindowInsetTop(); bottom = all.getStableInsetBottom();
                keys = all.getSystemWindowInsetBottom() > bottom ? all.getSystemWindowInsetBottom() : 0;
            }
            // With the keyboard up, the page ends above it.
            root.setPadding(left, 0, right, keys);
            if (keys > 0) bottom = 0;
            insets();
            return Build.VERSION.SDK_INT >= 30 ? WindowInsets.CONSUMED : all.consumeSystemWindowInsets();
        });
    }
    private void insets() {
        float dense = getResources().getDisplayMetrics().density;
        try { tell("insets", new JSONObject().put("top", Math.round(top / dense)).put("bottom", Math.round(bottom / dense)).toString()); } catch (JSONException never) { throw new IllegalStateException(never); }
    }

    @SuppressWarnings("deprecation") @Override public void onBackPressed() { if (page == null || cover != null) moveTaskToBack(true); else tell("back", "null"); }
    @Override public void onConfigurationChanged(Configuration now) { super.onConfigurationChanged(now); root.requestApplyInsets(); }

    // Coming and going -----------------------------------------------------------------------------

    @Override protected void onStart() {
        super.onStart();
        started = true;
        if (page != null) page.onResume();
        core.seen(this, true);
        if (core.locked && page != null) cover();
        tell("phone", "null");
        if (cover != null) unlock();
    }
    @Override protected void onStop() {
        super.onStop();
        started = false;
        core.seen(this, false);
        // With nobody looking, nothing has to be drawn.
        if (page != null) page.onPause();
    }
    @Override protected void onDestroy() {
        core.detach(this);
        if (isFinishing()) core.locked = core.set.getBoolean("lock", false);
        if (page != null) { root.removeView(page); page.destroy(); page = null; }
        super.onDestroy();
    }
    @Override protected void onNewIntent(Intent intent) { super.onNewIntent(intent); setIntent(intent); take(intent); }

    /** From a notification, a link with a code, or another app that shares a text. */
    private void take(Intent intent) {
        if (intent == null || (intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0) return;
        Uri data = intent.getData();
        JSONObject wish = new JSONObject();
        try {
            if ("open".equals(intent.getAction()) && data != null && "harnex-chat".equals(data.getScheme())) {
                wish.put("spot", data.getAuthority());
                if (data.getLastPathSegment() == null) wish.put("page", "server"); else wish.put("chat", data.getLastPathSegment());
            }
            else if (data != null && "harnex".equals(data.getScheme()) && "pair".equals(data.getHost())) wish.put("code", data.toString());
            else if (Intent.ACTION_SEND.equals(intent.getAction()) && intent.getStringExtra(Intent.EXTRA_TEXT) != null) wish.put("text", intent.getStringExtra(Intent.EXTRA_TEXT));
            else return;
        } catch (JSONException never) { throw new IllegalStateException(never); }
        intent.setAction(Intent.ACTION_MAIN).setData(null);
        core.wish(wish);
    }

    @Override protected void onActivityResult(int what, int result, Intent data) {
        super.onActivityResult(what, result, data);
        if (what == FILES && files != null) {
            Uri[] all = null;
            if (result == RESULT_OK && data != null) {
                ClipData many = data.getClipData();
                if (many != null) { all = new Uri[many.getItemCount()]; for (int i = 0; i < all.length; i++) all[i] = many.getItemAt(i).getUri(); } else if (data.getData() != null) all = new Uri[]{data.getData()};
            }
            // Another app must not make this one hand over its own files.
            if (all != null) for (Uri one : all) if (!"content".equals(one.getScheme()) || String.valueOf(one.getAuthority()).startsWith(getPackageName())) { all = null; break; }
            files.onReceiveValue(all);
            files = null;
        } else if (what == UNLOCK) known(result == RESULT_OK);
    }

    // Notifications ---------------------------------------------------------------------------------

    /** Asked once by itself, when the first agent begins, because that is when it makes sense. */
    @Override public void wantsNotes() { runOnUiThread(() -> { if (!core.notes.allowed() && core.set.getBoolean("notes", true) && !core.set.getBoolean("asked", false)) askNotes(false); }); }
    void askNotes(boolean wanted) {
        boolean before = core.set.getBoolean("asked", false);
        core.set.edit().putBoolean("asked", true).apply();
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED && (!before || shouldShowRequestPermissionRationale(Manifest.permission.POST_NOTIFICATIONS))) requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS}, NOTES);
        else if (wanted) startActivity(new Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, getPackageName()));
    }
    @Override public void onRequestPermissionsResult(int what, String[] names, int[] results) { super.onRequestPermissionsResult(what, names, results); WatchJob.plan(core); tell("phone", "null"); }

    // The lock --------------------------------------------------------------------------------------

    private void secure() { if (core.set.getBoolean("lock", false)) getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE); else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_SECURE); }
    void changeLock(boolean on) {
        if (on == core.set.getBoolean("lock", false)) return;
        prove(on ? "Lock Harnex" : "Unlock Harnex for good", () -> { core.set.edit().putBoolean("lock", on).apply(); core.locked = false; secure(); });
    }
    private void cover() {
        if (cover != null) return;
        LinearLayout all = column();
        ImageView mark = new ImageView(this);
        mark.setImageResource(R.drawable.mark);
        all.addView(mark, new LinearLayout.LayoutParams(size(56), size(56)));
        all.addView(words("Harnex is locked", 20, true));
        all.addView(key("Unlock", this::unlock));
        cover = all;
        root.addView(all, new FrameLayout.LayoutParams(-1, -1));
        // Nothing of what is behind it may be read out or pressed.
        if (page != null) page.setVisibility(View.INVISIBLE);
    }
    private void unlock() { prove("Open Harnex", () -> { core.locked = false; if (cover != null) { root.removeView(cover); cover = null; } if (page != null) page.setVisibility(View.VISIBLE); }); }

    /** Asks for the finger, the face or the code of the phone. */
    @SuppressWarnings("deprecation") private void prove(String title, Runnable then) {
        if (asking) return;
        KeyguardManager guard = getSystemService(KeyguardManager.class);
        // Without a screen lock there is nothing to ask for.
        if (!guard.isDeviceSecure()) { then.run(); tell("phone", "null"); return; }
        this.then = then;
        asking = true;
        if (Build.VERSION.SDK_INT >= 30) {
            new BiometricPrompt.Builder(this).setTitle(title).setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_WEAK | BiometricManager.Authenticators.DEVICE_CREDENTIAL).setConfirmationRequired(false).build()
                .authenticate(new CancellationSignal(), getMainExecutor(), new BiometricPrompt.AuthenticationCallback() {
                    @Override public void onAuthenticationSucceeded(BiometricPrompt.AuthenticationResult result) { known(true); }
                    @Override public void onAuthenticationError(int code, CharSequence why) { known(false); }
                });
        } else {
            core.excused = true;
            startActivityForResult(guard.createConfirmDeviceCredentialIntent(title, null), UNLOCK);
        }
    }
    private void known(boolean yes) {
        asking = false;
        Runnable now = then;
        then = null;
        if (yes && now != null) now.run();
        tell("phone", "null");
    }

    // Small screens made here, for when there is no page ------------------------------------------------

    private int size(int dp) { return Math.round(dp * getResources().getDisplayMetrics().density); }
    private LinearLayout column() {
        LinearLayout all = new LinearLayout(this);
        all.setOrientation(LinearLayout.VERTICAL);
        all.setGravity(Gravity.CENTER);
        all.setPadding(size(28), size(28), size(28), size(28));
        all.setBackgroundColor(Color.BLACK);
        all.setClickable(true);
        return all;
    }
    private TextView words(String text, int size, boolean strong) {
        TextView view = new TextView(this);
        view.setText(text);
        view.setTextSize(size);
        view.setTextColor(strong ? Color.WHITE : 0xffb4b4b4);
        view.setGravity(Gravity.CENTER);
        view.setPadding(0, size(14), 0, 0);
        if (strong) view.setTypeface(android.graphics.Typeface.create("sans-serif-medium", 0));
        return view;
    }
    private View key(String name, Runnable run) {
        Button key = new Button(this, null, 0);
        key.setText(name);
        key.setAllCaps(false);
        key.setTextSize(16);
        key.setTextColor(Color.BLACK);
        key.setGravity(Gravity.CENTER);
        key.setBackgroundResource(R.drawable.key);
        key.setMinHeight(size(50));
        key.setPadding(size(28), 0, size(28), 0);
        key.setClickable(true);
        key.setFocusable(true);
        key.setOnClickListener(view -> run.run());
        LinearLayout.LayoutParams at = new LinearLayout.LayoutParams(-2, size(50));
        at.topMargin = size(24);
        key.setLayoutParams(at);
        return key;
    }
    private void note(String title, String text, String name, Runnable run) {
        LinearLayout all = column();
        all.addView(words(title, 20, true));
        all.addView(words(text, 16, false));
        if (name != null) all.addView(key(name, run));
        root.addView(all, new FrameLayout.LayoutParams(-1, -1));
        if (splash != null) splash.ready();
    }

    /** Keeps what went wrong when the app broke, and offers it the next time. It is sent nowhere. */
    static final class Trap {
        static void set(Activity from) {
            Thread.UncaughtExceptionHandler usual = Thread.getDefaultUncaughtExceptionHandler();
            if (usual instanceof Kept) return;
            Thread.setDefaultUncaughtExceptionHandler(new Kept(from.getApplicationContext(), usual));
        }
        private static final class Kept implements Thread.UncaughtExceptionHandler {
            private final android.content.Context context; private final Thread.UncaughtExceptionHandler usual;
            Kept(android.content.Context context, Thread.UncaughtExceptionHandler usual) { this.context = context; this.usual = usual; }
            @Override public void uncaughtException(Thread thread, Throwable why) {
                java.io.StringWriter text = new java.io.StringWriter();
                why.printStackTrace(new java.io.PrintWriter(text));
                context.getSharedPreferences("set", MODE_PRIVATE).edit().putString("broke", "Android " + Build.VERSION.RELEASE + ", " + Build.MODEL + "\n" + text).commit();
                if (usual != null) usual.uncaughtException(thread, why);
            }
        }
        static void show(MainActivity screen) {
            String text = screen.core.set.getString("broke", null);
            if (text == null) return;
            screen.core.set.edit().remove("broke").apply();
            new AlertDialog.Builder(screen, android.R.style.Theme_DeviceDefault_Dialog_Alert).setTitle("Harnex closed by itself last time").setMessage("What went wrong can be copied, so that it can be looked at. It was not sent anywhere.").setPositiveButton("Copy it", (box, which) -> screen.getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("Harnex", text))).setNegativeButton("Close", null).show();
        }
    }
}
