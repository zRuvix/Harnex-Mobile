package app.harnex.mobile;

import android.app.KeyguardManager;
import android.app.RemoteInput;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import app.harnex.mobile.net.Link;
import app.harnex.mobile.net.Spot;
import com.jcraft.jsch.Identity;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import org.json.JSONException;
import org.json.JSONObject;

/** What the person said right in a notification, without opening the app. Only the app's own notifications reach this. */
public final class Replies extends BroadcastReceiver {
    static final String YES = "yes", NO = "no", TEXT = "text", WORDS = "words";
    private static final int ASK = -11;

    /** `harnex-reply://server/chat/question`, what they pressed is the action. */
    static Uri to(String spot, String chat, String ask) { return new Uri.Builder().scheme("harnex-reply").authority(spot).appendPath(chat).appendPath(ask.isEmpty() ? "-" : ask).build(); }

    @Override public void onReceive(Context context, Intent intent) {
        Uri data = intent.getData();
        String what = String.valueOf(intent.getAction());
        if (data == null || !"harnex-reply".equals(data.getScheme()) || data.getPathSegments().size() != 2) return;
        Core core = Core.of(context);
        Spot spot = core.spot(data.getAuthority());
        String chat = data.getPathSegments().get(0), ask = data.getPathSegments().get(1);
        Bundle said = RemoteInput.getResultsFromIntent(intent);
        CharSequence typed = said == null ? null : said.getCharSequence(WORDS);
        String words = typed == null ? "" : typed.toString().trim();
        if (spot == null || what.equals(TEXT) && words.isEmpty()) { core.notes.clear(data.getAuthority(), chat); return; }
        // Newer phones ask for this by themselves. On older ones nobody answers from a locked screen.
        if (context.getSystemService(KeyguardManager.class).isDeviceLocked() || core.set.getBoolean("lock", false)) { core.notes.told(spot, chat, "Not sent. Unlock the phone and open Harnex to answer."); return; }
        String text = words(chat, ask, what, words, intent.getStringExtra("once"));
        core.notes.told(spot, chat, "Sending");
        // The agent goes on now, so its next question should arrive at once too.
        if (spot.id.equals(core.active()) && !core.isSeen() && !LinkService.runs()) LinkService.start(core, true);
        PendingResult wait = goAsync();
        new Thread(() -> {
            String bad = "Harnex could not reach your server. Open the app to answer.";
            try { bad = send(core, spot, text); } catch (RuntimeException odd) { odd.printStackTrace(); }
            core.notes.told(spot, chat, bad == null ? what.equals(YES) ? "You said yes" : what.equals(NO) ? "You said no" : "Sent: " + words : bad);
            wait.finish();
        }, "reply").start();
    }

    private static String words(String chat, String ask, String what, String words, String once) {
        try {
            JSONObject about = new JSONObject().put("id", chat);
            boolean says = ask.equals("-");
            if (says) about.put("text", words).put("once", once == null ? "" : once);
            else about.put("ask", ask).put("answer", what.equals(YES) ? new JSONObject().put("say", "yes") : new JSONObject().put("say", what.equals(NO) ? "no" : "text").put("text", words));
            return new JSONObject().put("i", ASK).put("m", says ? "chat.say" : "chat.answer").put("p", about).toString();
        } catch (JSONException never) { throw new IllegalStateException(never); }
    }

    /** A short line of its own, so that nothing depends on whether the app is open. Gives back what went wrong. */
    private static String send(Core core, Spot spot, String text) {
        Identity key = Vault.key(spot.alias);
        if (key == null) return "The key of this phone is gone. Open the app.";
        CountDownLatch done = new CountDownLatch(1);
        String[] bad = {"Harnex could not reach your server. Open the app to answer."};
        Link link = new Link(spot, key, null);
        link.hear(new Link.Ear() {
            private boolean sent;
            @Override public void state(String state, String why) { if (state.equals("refused") || sent && state.equals("waiting")) { if (why != null) bad[0] = why; done.countDown(); } }
            @Override public void hello(JSONObject state) { if (!sent) { sent = true; link.send(text); } }
            @Override public void text(String said) {
                if (!said.startsWith("{\"i\":" + ASK)) return;
                try { JSONObject answer = new JSONObject(said), wrong = answer.optJSONObject("e"); bad[0] = wrong == null ? null : wrong.optString("message"); } catch (JSONException odd) { /* It stays wrong. */ }
                done.countDown();
            }
            @Override public void found(Spot found) {}
        });
        link.start();
        // Android gives a receiver a minute at most.
        try { done.await(40, TimeUnit.SECONDS); } catch (InterruptedException stop) { Thread.currentThread().interrupt(); }
        link.stop();
        return bad[0];
    }
}
