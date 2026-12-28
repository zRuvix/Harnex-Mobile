package app.harnex.mobile;

import android.animation.ValueAnimator;
import android.annotation.SuppressLint;
import android.app.Activity;
import android.graphics.Canvas;
import android.graphics.PixelFormat;
import android.os.Build;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.Looper;
import android.view.Choreographer;
import android.view.MotionEvent;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.View;
import java.io.IOException;

/**
 * Shows the {@link Opening} over the app while its pages load. It has a thread and a surface of its
 * own, because the phone's main thread is busy with the pages at that moment and would make it stutter.
 */
@SuppressLint("ViewConstructor")
final class Splash extends SurfaceView implements SurfaceHolder.Callback, Choreographer.FrameCallback {
    /** What it needs from the screen. Everything is called on the main thread. */
    interface Stage { void begin(); void behind(float scale); void end(); }

    /** The longest the app is waited for. What is behind it then says itself what is wrong. */
    private static final int MOST = 8000;
    private static boolean before;

    private final Handler main = new Handler(Looper.getMainLooper());
    private final Stage stage;
    private final Opening opening;
    private final HandlerThread thread = new HandlerThread("Opening", android.os.Process.THREAD_PRIORITY_DISPLAY);
    /** After the first time it is over sooner. */
    private final float speed;
    private final float dense;
    private Handler own;
    private Choreographer clock;
    private boolean begun, over;
    private volatile boolean ready, hurry, gone, free;
    private volatile int width, height;
    private float t, dive = -1;
    private long last;
    private boolean shown;

    private Splash(Activity screen, Stage stage) throws IOException {
        super(screen);
        this.stage = stage;
        opening = new Opening(getResources().openRawResource(R.raw.ribbon));
        speed = before ? 1.7f : 1;
        before = true;
        dense = getResources().getDisplayMetrics().density;
        setZOrderOnTop(true);
        getHolder().setFormat(PixelFormat.TRANSLUCENT);
        getHolder().addCallback(this);
        setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        // Without a surface, for whatever reason, the app opens all the same.
        main.postDelayed(this::free, 600);
        main.postDelayed(this::ready, MOST);
    }

    /** Null when the person has turned movement off, or when it cannot be shown. */
    static Splash over(Activity screen, Stage stage) {
        if (!ValueAnimator.areAnimatorsEnabled()) return null;
        try { return new Splash(screen, stage); } catch (IOException | RuntimeException none) { return null; }
    }

    /** Android's own start lies over everything. It goes at once, because the same tile is here, and only then this one moves. */
    void take(Activity screen) { if (Build.VERSION.SDK_INT >= 31) New.take(screen, this::free); }
    /** Apart from the rest, because older phones do not know these classes, and no lambda, because the packager does not. */
    private static final class New {
        static void take(Activity screen, final Runnable then) {
            screen.getSplashScreen().setOnExitAnimationListener(new android.window.SplashScreen.OnExitAnimationListener() {
                @Override public void onSplashScreenExit(android.window.SplashScreenView old) { old.remove(); then.run(); }
            });
        }
    }
    /** Nothing lies over it any more. The pages keep the main thread busy from here on, which no longer matters. */
    private void free() { free = true; begin(); }

    /** The app behind it can be seen now. */
    void ready() { ready = true; if (own == null) end(); }

    private void begin() { if (begun) return; begun = true; stage.begin(); }
    private void end() {
        if (over) return;
        over = true;
        gone = true;
        main.removeCallbacksAndMessages(null);
        begin();
        stage.end();
        thread.quitSafely();
    }
    @Override protected void onDetachedFromWindow() { gone = true; main.removeCallbacksAndMessages(null); thread.quitSafely(); super.onDetachedFromWindow(); }

    /** Who does not want to wait presses anywhere. */
    @SuppressLint("ClickableViewAccessibility") @Override public boolean onTouchEvent(MotionEvent event) { hurry = true; return true; }

    @Override public void surfaceCreated(SurfaceHolder holder) {
        if (over || own != null) return;
        thread.start();
        own = new Handler(thread.getLooper());
        own.post(() -> { clock = Choreographer.getInstance(); clock.postFrameCallback(this); });
    }
    @Override public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) { this.width = width; this.height = height; }
    /** The app was left while it opened. The thread may still draw, so it is waited for. */
    @Override public void surfaceDestroyed(SurfaceHolder holder) {
        gone = true;
        if (own != null) { thread.quitSafely(); try { thread.join(300); } catch (InterruptedException stop) { Thread.currentThread().interrupt(); } }
        main.post(this::end);
    }

    @Override public void doFrame(long nanos) {
        if (gone) return;
        long now = nanos / 1_000_000;
        // A picture that comes late makes it slower and does not leave out a part.
        if (last > 0 && free) t += Math.min(34, now - last) * (hurry ? speed * 2.2f : speed);
        last = now;
        if (dive < 0 && ready && t >= Opening.DRAW + Opening.REST) dive = t;
        float scale = 0;
        if (width > 0) {
            Surface surface = getHolder().getSurface();
            Canvas canvas = null;
            try {
                canvas = surface.lockHardwareCanvas();
                scale = opening.draw(canvas, width, height, dense, t, dive);
            } catch (RuntimeException lost) {
                main.post(this::end);
                return;
            } finally { if (canvas != null) try { surface.unlockCanvasAndPost(canvas); } catch (RuntimeException lost) { gone = true; main.post(this::end); } }
            if (!shown) { shown = true; main.postDelayed(this::free, Build.VERSION.SDK_INT >= 31 ? 220 : 0); }
        }
        if (scale > 0) { float shown = scale; main.post(() -> { if (!over) stage.behind(shown); }); }
        if (dive >= 0 && t >= dive + Opening.DIVE) main.post(this::end); else clock.postFrameCallback(this);
    }
}
