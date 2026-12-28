package app.harnex.mobile;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.graphics.Insets;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.ImageButton;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Shows a page that runs on the server, through the secure line. It knows nothing of the app around it. */
public final class PreviewActivity extends Activity {
    private WebView page;
    private TextView title, place;
    private View line;
    private ImageButton wide;
    private ValueCallback<Uri[]> files;
    private int port;
    private boolean desk;
    private String usual;

    @SuppressLint("SetJavaScriptEnabled")
    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        port = getIntent().getIntExtra("port", 0);
        String path = getIntent().getStringExtra("path");
        LinearLayout all = new LinearLayout(this);
        all.setOrientation(LinearLayout.VERTICAL);
        all.setBackgroundColor(Color.BLACK);
        LinearLayout bar = new LinearLayout(this);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        bar.setPadding(size(4), 0, size(4), 0);
        bar.addView(key(R.drawable.close, "Close", view -> finish()));
        LinearLayout names = new LinearLayout(this);
        names.setOrientation(LinearLayout.VERTICAL);
        title = words(15, Color.WHITE);
        title.setText(getIntent().getStringExtra("title"));
        place = words(12, 0xffb4b4b4);
        names.addView(title);
        names.addView(place);
        bar.addView(names, new LinearLayout.LayoutParams(0, -2, 1));
        bar.addView(wide = key(R.drawable.wide, "Show it like on a computer", view -> widen()));
        bar.addView(key(R.drawable.reload, "Load it again", view -> page.reload()));
        all.addView(bar, new LinearLayout.LayoutParams(-1, size(56)));
        line = new View(this);
        line.setBackgroundColor(Color.WHITE);
        line.setPivotX(0);
        all.addView(line, new LinearLayout.LayoutParams(-1, size(2)));
        page = new WebView(this);
        all.addView(page, new LinearLayout.LayoutParams(-1, 0, 1));
        setContentView(all);
        getWindow().setStatusBarColor(Color.BLACK);
        getWindow().setNavigationBarColor(Color.BLACK);
        if (Core.of(this).set.getBoolean("lock", false)) getWindow().addFlags(android.view.WindowManager.LayoutParams.FLAG_SECURE);
        if (Build.VERSION.SDK_INT >= 30) {
            getWindow().setDecorFitsSystemWindows(false);
            all.setOnApplyWindowInsetsListener((view, now) -> { Insets bars = now.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime()); all.setPadding(bars.left, bars.top, bars.right, bars.bottom); return WindowInsets.CONSUMED; });
        } else all.setFitsSystemWindows(true);

        Core core = Core.of(this);
        WebSettings set = page.getSettings();
        usual = set.getUserAgentString();
        set.setJavaScriptEnabled(true);
        set.setDomStorageEnabled(true);
        set.setAllowFileAccess(false);
        set.setAllowContentAccess(false);
        set.setUseWideViewPort(true);
        set.setBuiltInZoomControls(true);
        set.setDisplayZoomControls(false);
        set.setMediaPlaybackRequiresUserGesture(false);
        // The secret lets this page through the door, and no other app.
        set.setUserAgentString(usual + " " + core.secret);
        page.setWebViewClient(new WebViewClient() {
            @Override public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest ask) {
                // A site often talks to another port of the same machine, like its API.
                Uri to = ask.getUrl();
                if (isLocal(to) && to.getPort() > 0 && to.getPort() != mine) try { core.door(to.getPort()); } catch (java.io.IOException no) { /* The page shows its own error. */ }
                return null;
            }
            @Override public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest ask) { if (isLocal(ask.getUrl())) return false; Bridge.browse(PreviewActivity.this, ask.getUrl()); return true; }
            @Override public void onPageStarted(WebView view, String url, Bitmap icon) { where(url); }
            @Override public void onPageFinished(WebView view, String url) { if (desk) view.evaluateJavascript("(function(){var m=document.querySelector('meta[name=viewport]');if(m)m.content='width=1200'})()", null); }
            @Override public void doUpdateVisitedHistory(WebView view, String url, boolean again) { where(url); }
            @Override public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail why) { finish(); return true; }
        });
        page.setWebChromeClient(new WebChromeClient() {
            @Override public void onProgressChanged(WebView view, int now) { line.animate().scaleX(now / 100f).setDuration(120); line.animate().alpha(now == 100 ? 0 : 1).setDuration(200); }
            @Override public void onReceivedTitle(WebView view, String name) { if (name != null && !name.isEmpty() && !name.startsWith("localhost") && !name.startsWith("http")) title.setText(name); }
            @Override public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> back, FileChooserParams want) {
                if (files != null) files.onReceiveValue(null);
                files = back;
                try { startActivityForResult(want.createIntent(), 1); return true; } catch (RuntimeException none) { files = null; return false; }
            }
        });
        new Thread(() -> {
            int door;
            try { door = core.door(port); } catch (java.io.IOException no) { door = 0; }
            int found = door;
            runOnUiThread(() -> { if (isFinishing()) return; mine = found; if (found == 0) { title.setText("This phone has no free port"); return; } page.loadUrl("http://localhost:" + found + (path == null || !path.startsWith("/") ? "/" : path)); });
        }).start();
    }
    private int mine;
    private static boolean isLocal(Uri to) { return "http".equals(to.getScheme()) && ("localhost".equals(to.getHost()) || "127.0.0.1".equals(to.getHost())); }
    private void where(String url) { Uri now = Uri.parse(url); if (isLocal(now)) place.setText("Port " + (now.getPort() == mine ? port : now.getPort()) + (now.getPath() == null ? "" : now.getPath())); }

    /** Pages often look different on a wide screen. */
    private void widen() {
        desk = !desk;
        WebSettings set = page.getSettings();
        set.setUserAgentString((desk ? usual.replaceAll("\\(Linux; Android[^)]*\\)", "(X11; Linux x86_64)").replace(" Mobile", "") : usual) + " " + Core.of(this).secret);
        set.setLoadWithOverviewMode(desk);
        wide.setImageTintList(android.content.res.ColorStateList.valueOf(desk ? 0xff7cc0ff : Color.WHITE));
        wide.setContentDescription(desk ? "Show it like on a phone" : "Show it like on a computer");
        page.reload();
    }

    @Override protected void onActivityResult(int what, int result, Intent data) { super.onActivityResult(what, result, data); if (files != null) { files.onReceiveValue(WebChromeClient.FileChooserParams.parseResult(result, data)); files = null; } }
    @SuppressWarnings("deprecation") @Override public void onBackPressed() { if (page.canGoBack()) page.goBack(); else finish(); }
    @Override protected void onStart() { super.onStart(); Core core = Core.of(this); core.seen(this, true); page.onResume(); if (core.locked) finish(); }
    @Override protected void onStop() { super.onStop(); Core.of(this).seen(this, false); page.onPause(); }
    @Override protected void onDestroy() { page.destroy(); super.onDestroy(); }

    private int size(int dp) { return Math.round(dp * getResources().getDisplayMetrics().density); }
    private TextView words(int size, int color) { TextView view = new TextView(this); view.setTextSize(size); view.setTextColor(color); view.setSingleLine(true); view.setEllipsize(android.text.TextUtils.TruncateAt.END); return view; }
    private ImageButton key(int icon, String name, View.OnClickListener press) {
        ImageButton key = new ImageButton(this, null, 0);
        key.setImageResource(icon);
        key.setContentDescription(name);
        key.setScaleType(android.widget.ImageView.ScaleType.CENTER);
        android.util.TypedValue ripple = new android.util.TypedValue();
        getTheme().resolveAttribute(android.R.attr.selectableItemBackgroundBorderless, ripple, true);
        key.setBackgroundResource(ripple.resourceId);
        key.setClickable(true);
        key.setFocusable(true);
        key.setOnClickListener(press);
        key.setLayoutParams(new LinearLayout.LayoutParams(size(48), size(48)));
        return key;
    }
}
