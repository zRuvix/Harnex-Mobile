package app.harnex.mobile;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.RemoteInput;
import android.content.Context;
import android.content.Intent;
import android.graphics.drawable.Icon;
import android.net.Uri;
import android.os.Build;
import android.service.notification.StatusBarNotification;
import app.harnex.mobile.net.Spot;
import org.json.JSONObject;

/** What the app says when it is not on the screen. */
final class Notes {
    static final String ASKS = "asks", DONE = "done", ALERTS = "alerts", LINE = "line";
    static final int LINE_ID = 1, COLOR = 0xfff0461f;
    private final Context context;
    private final NotificationManager manager;

    Notes(Context context) {
        this.context = context;
        manager = context.getSystemService(NotificationManager.class);
        channel(ASKS, "An agent asks", "An agent waits for your answer", NotificationManager.IMPORTANCE_HIGH);
        channel(DONE, "An agent is done", "An agent finished, reached a limit, or could not go on", NotificationManager.IMPORTANCE_DEFAULT);
        channel(ALERTS, "Your server", "Its disk is full, its memory runs out, or something crashed", NotificationManager.IMPORTANCE_HIGH);
        channel(LINE, "Connected", "Shown while Harnex stays connected to hear from your agents", NotificationManager.IMPORTANCE_MIN);
    }
    private void channel(String id, String name, String about, int weight) {
        NotificationChannel channel = new NotificationChannel(id, name, weight);
        channel.setDescription(about);
        channel.setShowBadge(!id.equals(LINE));
        manager.createNotificationChannel(channel);
    }

    boolean allowed() { return manager.areNotificationsEnabled(); }

    void news(Spot spot, JSONObject news, boolean many) {
        android.content.SharedPreferences set = context.getSharedPreferences("set", Context.MODE_PRIVATE);
        String title = news.optString("title"), text = news.optString("text"), kind = news.optString("kind"), chat = news.optString("chat"), ask = news.optString("ask"), wants = news.optString("wants");
        boolean asks = kind.equals("asks"), alert = kind.equals("alert");
        if (!set.getBoolean("notes", true) || !set.getBoolean(asks ? "asks" : alert ? "alerts" : "done", true) || !allowed()) return;
        String channel = asks ? ASKS : alert ? ALERTS : DONE;
        // On a locked screen, only that something happened.
        Notification open = new Notification.Builder(context, channel).setSmallIcon(R.drawable.mark).setColor(COLOR).setContentTitle(asks ? "An agent asks" : alert ? "Your server has something to say" : kind.equals("limit") ? "An agent has reached a limit" : "An agent is done").build();
        Notification.Builder note = new Notification.Builder(context, channel)
            .setSmallIcon(R.drawable.mark).setColor(COLOR)
            .setContentTitle(alert ? title : asks ? title + " asks" : kind.equals("failed") ? title + " could not go on" : kind.equals("limit") ? title + " waits for its limit" : title + " is done")
            .setContentText(text).setStyle(new Notification.BigTextStyle().bigText(text))
            .setContentIntent(open(spot.id, alert ? "" : chat)).setAutoCancel(true).setShowWhen(true).setWhen(System.currentTimeMillis())
            .setCategory(asks ? Notification.CATEGORY_MESSAGE : alert ? Notification.CATEGORY_ERROR : Notification.CATEGORY_STATUS)
            .setVisibility(Notification.VISIBILITY_PRIVATE).setPublicVersion(open);
        if (many) note.setSubText(spot.name);
        // With a lock on the app, answers are given in it.
        if (!chat.isEmpty() && !set.getBoolean("lock", false)) {
            if (asks && wants.equals("yes")) note.addAction(press("Yes", Replies.YES, spot.id, chat, ask, null)).addAction(press("No", Replies.NO, spot.id, chat, ask, null));
            else if (asks && wants.equals("text")) note.addAction(press("Answer", Replies.TEXT, spot.id, chat, ask, "Your answer"));
            else if (kind.equals("done") || kind.equals("failed")) note.addAction(press("Reply", Replies.TEXT, spot.id, chat, "", "Say what is next"));
        }
        manager.notify(tag(spot.id, alert ? "alert " + title : chat), 2, note.build());
    }
    private static String tag(String spot, String about) { return spot + "/" + about; }
    private PendingIntent open(String spot, String chat) {
        Uri.Builder to = new Uri.Builder().scheme("harnex-chat").authority(spot);
        if (!chat.isEmpty()) to.appendPath(chat);
        Intent open = new Intent(context, MainActivity.class).setAction("open").setData(to.build()).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        return PendingIntent.getActivity(context, 0, open, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }
    /** A key under a notification. With `hint`, one can type there. */
    private Notification.Action press(String name, String what, String spot, String chat, String ask, String hint) {
        Intent intent = new Intent(context, Replies.class).setAction(what).setData(Replies.to(spot, chat, ask)).putExtra("once", "note-" + Long.toHexString(new java.security.SecureRandom().nextLong()));
        // Android writes the typed words into it, so that one has to stay open. It only ever goes to this app.
        int open = hint == null ? PendingIntent.FLAG_IMMUTABLE : Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0;
        Notification.Action.Builder action = new Notification.Action.Builder(Icon.createWithResource(context, R.drawable.mark), name, PendingIntent.getBroadcast(context, 0, intent, open | PendingIntent.FLAG_UPDATE_CURRENT));
        if (hint != null) action.addRemoteInput(new RemoteInput.Builder(Replies.WORDS).setLabel(hint).build());
        if (Build.VERSION.SDK_INT >= 31) action.setAuthenticationRequired(true);
        return action.build();
    }
    /** What became of an answer that was given here. */
    void told(Spot spot, String chat, String text) {
        if (!allowed()) return;
        manager.notify(tag(spot.id, chat), 2, new Notification.Builder(context, DONE).setSmallIcon(R.drawable.mark).setColor(COLOR).setContentTitle(text).setOnlyAlertOnce(true).setContentIntent(open(spot.id, chat)).setAutoCancel(true).setVisibility(Notification.VISIBILITY_PRIVATE).setTimeoutAfter(60_000).build());
    }
    void clear(String spot, String chat) { manager.cancel(tag(spot, chat), 2); }

    Notification line(String text) {
        PendingIntent press = PendingIntent.getActivity(context, 0, new Intent(context, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP), PendingIntent.FLAG_IMMUTABLE);
        return new Notification.Builder(context, LINE).setSmallIcon(R.drawable.mark).setColor(COLOR).setContentTitle(text).setContentIntent(press).setOngoing(true).setShowWhen(false).setCategory(Notification.CATEGORY_SERVICE).build();
    }
    void lineSays(String text) { if (allowed()) manager.notify(LINE_ID, line(text)); }

    /** The person is here now, so there is nothing left to call them for. */
    void clear() { for (StatusBarNotification note : manager.getActiveNotifications()) if (note.getId() != LINE_ID) manager.cancel(note.getTag(), note.getId()); }
}
