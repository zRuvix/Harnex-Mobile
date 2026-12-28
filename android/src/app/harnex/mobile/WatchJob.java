package app.harnex.mobile;

import android.app.job.JobInfo;
import android.app.job.JobParameters;
import android.app.job.JobScheduler;
import android.app.job.JobService;
import android.content.ComponentName;
import android.content.Context;
import app.harnex.mobile.net.Link;
import app.harnex.mobile.net.Spot;
import com.jcraft.jsch.Identity;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import org.json.JSONException;
import org.json.JSONObject;

/** Looks now and then whether something happened on the servers. Android decides when exactly, about every 15 minutes. */
public final class WatchJob extends JobService {
    private volatile boolean stopped;

    static void plan(Core core) {
        JobScheduler jobs = core.context.getSystemService(JobScheduler.class);
        if (core.active() == null || !core.set.getBoolean("notes", true) || !core.notes.allowed()) { jobs.cancel(1); return; }
        if (jobs.getPendingJob(1) != null) return;
        jobs.schedule(new JobInfo.Builder(1, new ComponentName(core.context, WatchJob.class)).setPeriodic(15 * 60_000L).setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY).setPersisted(true).build());
    }

    @Override public boolean onStartJob(JobParameters job) {
        Core core = Core.of(this);
        if (core.isSeen()) return false;
        new Thread(() -> {
            for (Spot spot : core.spots()) if (!stopped && !(LinkService.runs() && spot.id.equals(core.active()))) look(core, spot);
            jobFinished(job, false);
        }, "watch").start();
        return true;
    }
    @Override public boolean onStopJob(JobParameters job) { stopped = true; return false; }

    private static void look(Core core, Spot spot) {
        Identity key = Vault.key(spot.alias);
        if (key == null) return;
        CountDownLatch done = new CountDownLatch(1);
        Link link = new Link(spot, key, null);
        link.hear(new Link.Ear() {
            @Override public void state(String state, String why) { if (state.equals("waiting") || state.equals("refused")) done.countDown(); }
            @Override public void hello(JSONObject state) { link.send("{\"i\":" + Core.NEWS + ",\"m\":\"news\",\"p\":{\"since\":" + spot.heard + "}}"); }
            @Override public void text(String text) {
                if (!text.startsWith("{\"i\":" + Core.NEWS)) return;
                try { core.hear(spot, new JSONObject(text).optJSONArray("r"), !core.isSeen()); } catch (JSONException odd) { /* Next time. */ }
                done.countDown();
            }
            @Override public void found(Spot found) {}
        });
        link.start();
        try { done.await(45, TimeUnit.SECONDS); } catch (InterruptedException stop) { Thread.currentThread().interrupt(); }
        link.stop();
    }
}
