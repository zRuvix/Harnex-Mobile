package app.harnex.mobile;

import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import app.harnex.mobile.net.Spot;

/** Keeps the line up while an agent works and the app is not on the screen, so that its question arrives at once. */
public final class LinkService extends Service {
    private static boolean runs;
    static boolean runs() { return runs; }
    private static Context app;
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static final Runnable END = () -> { Core core = Core.of(app); if (core.workers() == 0 && !core.isSeen()) { stop(app); core.restSoon(); } };

    /** Only possible right when the app leaves the screen. Android does not allow it later. */
    static boolean start(Core core) { return start(core, core.workers() > 0); }
    /** `works`: something does, or will in a moment because the person just answered from a notification. */
    static boolean start(Core core, boolean works) {
        app = core.context;
        if (core.active() == null || !works || !core.set.getBoolean("notes", true) || !core.set.getBoolean("quiet", true) || !core.notes.allowed()) return false;
        try { app.startForegroundService(new Intent(app, LinkService.class)); runs = true; if (core.workers() == 0) MAIN.postDelayed(END, 180_000); return true; } catch (RuntimeException no) { return false; }
    }
    static void stop(Context context) { MAIN.removeCallbacks(END); if (runs) context.stopService(new Intent(context, LinkService.class)); runs = false; }

    /** An agent began or ended. */
    static void changed(Core core) {
        if (!runs) return;
        MAIN.removeCallbacks(END);
        int count = core.workers();
        core.notes.lineSays(words(core));
        // It may only have asked something, and goes on after the answer.
        if (count == 0) MAIN.postDelayed(END, 180_000);
    }
    private static String words(Core core) {
        Spot spot = core.spot(core.active());
        int count = core.workers();
        String where = spot == null ? "your server" : spot.name;
        return count == 0 ? "Connected to " + where : count == 1 ? "1 agent works on " + where : count + " agents work on " + where;
    }

    @Override public int onStartCommand(Intent intent, int flags, int id) {
        Core core = Core.of(this);
        app = core.context;
        try {
            if (Build.VERSION.SDK_INT >= 34) startForeground(Notes.LINE_ID, core.notes.line(words(core)), ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE);
            else startForeground(Notes.LINE_ID, core.notes.line(words(core)));
            runs = true;
            core.connect();
        } catch (RuntimeException no) { runs = false; stopSelf(); }
        return START_NOT_STICKY;
    }
    @Override public void onDestroy() { runs = false; super.onDestroy(); }
    @Override public IBinder onBind(Intent intent) { return null; }
}
