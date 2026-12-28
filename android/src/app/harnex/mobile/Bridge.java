package app.harnex.mobile;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.ContentValues;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.provider.MediaStore;
import android.util.Base64;
import android.view.HapticFeedbackConstants;
import android.webkit.JavascriptInterface;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.util.HashMap;
import java.util.Map;
import org.json.JSONException;
import org.json.JSONObject;

/** What the app's own page can ask the phone for. `app/src/native.ts` is the other end. No other page ever gets to see this. */
public final class Bridge {
    private final MainActivity screen;
    private final Core core;
    Bridge(MainActivity screen) { this.screen = screen; core = Core.of(screen); }
    private void later(Runnable run) { screen.runOnUiThread(run); }

    @JavascriptInterface public String phone() { return core.phone(core.notes.allowed()); }
    @JavascriptInterface public void send(String text) { core.send(text); }
    @JavascriptInterface public void open(String id) { core.open(id); }
    @JavascriptInterface public void retry() { core.retry(); }
    @JavascriptInterface public void pair(String code, String device) { core.pair(code, device); }
    @JavascriptInterface public void setup(String json) { core.setup(object(json)); }
    @JavascriptInterface public void answer(boolean yes) { core.answer(yes); }
    @JavascriptInterface public void cancel() { core.cancel(); }
    @JavascriptInterface public void forget(String id) { core.forget(id); }
    @JavascriptInterface public void change(String id, String json) { core.change(id, object(json)); }
    @JavascriptInterface public void ready() { later(screen::pageReady); }
    @JavascriptInterface public void leave() { later(() -> screen.moveTaskToBack(true)); }
    @JavascriptInterface public String program(String arch, int from) { return core.program(arch, from); }

    @JavascriptInterface public void preview(int port, String path, String title) {
        later(() -> screen.startActivity(new Intent(screen, PreviewActivity.class).putExtra("port", port).putExtra("path", path).putExtra("title", title)));
    }
    @JavascriptInterface public void browse(String url) { later(() -> browse(screen, Uri.parse(url))); }
    static void browse(android.app.Activity from, Uri to) {
        String scheme = String.valueOf(to.getScheme()).toLowerCase(java.util.Locale.ROOT);
        if (!scheme.equals("https") && !scheme.equals("http") && !scheme.equals("mailto")) return;
        try { from.startActivity(new Intent(Intent.ACTION_VIEW, to).addCategory(Intent.CATEGORY_BROWSABLE)); } catch (RuntimeException none) { android.widget.Toast.makeText(from, "No app on this phone opens that", android.widget.Toast.LENGTH_LONG).show(); }
    }

    @JavascriptInterface public void copy(String text) { later(() -> screen.getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("Harnex", text))); }
    @JavascriptInterface public String paste() {
        try {
            ClipData clip = screen.getSystemService(ClipboardManager.class).getPrimaryClip();
            CharSequence text = clip == null || clip.getItemCount() == 0 ? null : clip.getItemAt(0).coerceToText(screen);
            return text == null ? "" : text.toString();
        } catch (RuntimeException no) { return ""; }
    }
    @JavascriptInterface public void share(String text) { later(() -> screen.startActivity(Intent.createChooser(new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text), null))); }

    @JavascriptInterface public void buzz(String kind) {
        later(() -> screen.page().performHapticFeedback(Build.VERSION.SDK_INT < 30 ? kind.equals("tick") ? HapticFeedbackConstants.CLOCK_TICK : HapticFeedbackConstants.VIRTUAL_KEY : kind.equals("yes") ? HapticFeedbackConstants.CONFIRM : kind.equals("no") ? HapticFeedbackConstants.REJECT : HapticFeedbackConstants.CLOCK_TICK));
    }
    @JavascriptInterface public void keyboard(String kind) { later(() -> screen.page().raw(kind.equals("raw"))); }

    @JavascriptInterface public void notify(String json) {
        JSONObject change = object(json);
        android.content.SharedPreferences.Editor edit = core.set.edit();
        String[][] names = {{"on", "notes"}, {"done", "done"}, {"asks", "asks"}, {"alerts", "alerts"}, {"quiet", "quiet"}};
        for (String[] name : names) if (change.has(name[0])) edit.putBoolean(name[1], change.optBoolean(name[0]));
        edit.apply();
        later(() -> { WatchJob.plan(core); if (change.optBoolean("on") && !core.notes.allowed()) screen.askNotes(true); else screen.tell("phone", "null"); });
    }
    @JavascriptInterface public void lock(boolean on) { later(() -> screen.changeLock(on)); }
    @JavascriptInterface public void awake(boolean on) { core.set.edit().putBoolean("awake", on).apply(); later(() -> { screen.keepAwake(); screen.tell("phone", "null"); }); }

    // Files that go into the phone's downloads ------------------------------------------------

    private static final class Saving { String name; OutputStream out; Uri uri; File file; }
    private final Map<String, Saving> saving = new HashMap<>();
    private int saves;

    @JavascriptInterface public synchronized String saveOpen(String name, String mime) {
        Saving now = new Saving();
        now.name = name.replaceAll("[/\\\\\\p{Cntrl}]", "_");
        try {
            if (Build.VERSION.SDK_INT >= 29) {
                ContentValues about = new ContentValues();
                about.put(MediaStore.Downloads.DISPLAY_NAME, now.name);
                about.put(MediaStore.Downloads.MIME_TYPE, mime.isEmpty() ? "application/octet-stream" : mime);
                about.put(MediaStore.Downloads.IS_PENDING, 1);
                now.uri = screen.getContentResolver().insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, about);
                if (now.uri == null) return "";
                now.out = screen.getContentResolver().openOutputStream(now.uri);
            } else {
                File folder = screen.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS);
                now.file = new File(folder, now.name);
                for (int i = 1; now.file.exists(); i++) now.file = new File(folder, i + "-" + now.name);
                now.out = new FileOutputStream(now.file);
            }
        } catch (IOException | RuntimeException no) { return ""; }
        String id = "f" + ++saves;
        saving.put(id, now);
        return id;
    }
    /** The same, for a file that goes to another app of this phone. */
    @JavascriptInterface public synchronized String shareOpen(String name) {
        Saving now = new Saving();
        now.name = name.replaceAll("[/\\\\\\p{Cntrl}]", "_");
        if (now.name.matches("\\.*")) return "";
        try {
            Shared.tidy(screen);
            File folder = new File(Shared.folder(screen), Long.toHexString(new java.security.SecureRandom().nextLong() | 1L << 62));
            if (!folder.mkdirs()) return "";
            now.file = new File(folder, now.name);
            now.out = new FileOutputStream(now.file);
        } catch (IOException | RuntimeException no) { return ""; }
        String id = "f" + ++saves;
        saving.put(id, now);
        return id;
    }
    @JavascriptInterface public synchronized boolean shareClose(String id, boolean good) {
        Saving now = saving.remove(id);
        if (now == null) return false;
        try { now.out.close(); } catch (IOException no) { good = false; }
        if (!good) { now.file.delete(); return false; }
        Uri uri = Shared.of(now.file);
        Intent send = new Intent(Intent.ACTION_SEND).setType(Shared.kind(now.name)).putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        send.setClipData(ClipData.newRawUri(now.name, uri));
        later(() -> screen.startActivity(Intent.createChooser(send, null).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)));
        return true;
    }
    @JavascriptInterface public synchronized boolean saveWrite(String id, String data) {
        try { saving.get(id).out.write(Base64.decode(data, Base64.DEFAULT)); return true; } catch (IOException | RuntimeException no) { return false; }
    }
    @JavascriptInterface public synchronized String saveClose(String id, boolean good) {
        Saving now = saving.remove(id);
        if (now == null) return "";
        try { now.out.close(); } catch (IOException no) { good = false; }
        if (now.uri != null) {
            if (!good) { screen.getContentResolver().delete(now.uri, null, null); return ""; }
            ContentValues about = new ContentValues();
            about.put(MediaStore.Downloads.IS_PENDING, 0);
            screen.getContentResolver().update(now.uri, about, null, null);
            return "Downloads";
        }
        if (!good) { now.file.delete(); return ""; }
        return now.file.getPath();
    }

    private static JSONObject object(String json) { try { return new JSONObject(json); } catch (JSONException odd) { return new JSONObject(); } }
}
