package app.harnex.mobile;

import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.PorterDuff;
import android.graphics.PorterDuffXfermode;
import java.io.DataInputStream;
import java.io.IOException;
import java.io.InputStream;

/**
 * How the app opens, as pictures of a moment. A pen draws the ribbon of the logo in one line, the
 * ribbon swells behind it and lies over itself where it crosses. Then one looks through its upper
 * loop and flies into the app behind it.
 *
 * The ribbon is not redrawn from memory: its two edges are the points of brand/icon.svg, pair by
 * pair, so once the pen is through, it is the logo itself.
 */
final class Opening {
    /** The tile on the screen, in dp. The same size as in Android's own start, so nothing jumps. */
    static final float TILE = 132;
    static final int DRAW = 860, REST = 90, DIVE = 490;
    private static final int ORANGE = 0xfff0461f, CREAM = 0xfff3f0e8;
    /** The two times the ribbon goes through the middle, and how many points it needs to swell. */
    private static final int FIRST = 120, SECOND = 360, TAIL = 96;

    private final int count;
    private final float[] left, right, eye;
    private final Path line = new Path(), over = new Path(), hole = new Path(), tile = new Path();
    private final Paint fill = new Paint(Paint.ANTI_ALIAS_FLAG), edge = new Paint(Paint.ANTI_ALIAS_FLAG), clear = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Matrix turn = new Matrix();

    Opening(InputStream shape) throws IOException {
        try (DataInputStream in = new DataInputStream(new java.io.BufferedInputStream(shape, 4096))) {
            count = in.readUnsignedShort();
            int around = in.readUnsignedShort();
            left = points(in, count);
            right = points(in, count);
            eye = points(in, around);
        }
        for (int i = 0; i < eye.length; i += 2) if (i == 0) hole.moveTo(eye[0], eye[1]); else hole.lineTo(eye[i], eye[i + 1]);
        hole.close();
        tile.addRoundRect(0, 0, 512, 512, 116, 116, Path.Direction.CW);
        edge.setStyle(Paint.Style.STROKE);
        edge.setStrokeJoin(Paint.Join.ROUND);
        edge.setColor(ORANGE);
        clear.setXfermode(new PorterDuffXfermode(PorterDuff.Mode.CLEAR));
    }
    private static float[] points(DataInputStream in, int count) throws IOException {
        float[] all = new float[count * 2];
        for (int i = 0; i < all.length; i++) all[i] = in.readUnsignedShort() / 10f;
        return all;
    }

    // Movement -------------------------------------------------------------------------------------

    private static float clip(float x) { return x < 0 ? 0 : x > 1 ? 1 : x; }
    /** Starts by itself, is fastest in the middle, and comes in softly. */
    private static float glide(float x) { x = clip(x); return x < .42f ? 2.834f * x * x : 1 - .5f * (float) Math.pow((1 - x) / .58f, 2.6); }
    private static float soft(float x) { x = clip(x); return x * x * (3 - 2 * x); }
    /** Goes a little too far and comes back. */
    private static float spring(float x) { x = clip(x) - 1; return 1 + 2.2f * x * x * x + 1.2f * x * x; }
    /** Up and down once. */
    private static float hump(float x) { x = clip(x); return (float) Math.sin(Math.PI * x); }

    /**
     * Draws one moment and returns how large the app behind it is, or 0 while it is not seen.
     *
     * @param t     milliseconds since it began
     * @param dive  since when it flies into the app, or -1 while the app is not ready
     */
    float draw(Canvas canvas, int width, int height, float dense, float t, float dive) {
        canvas.drawColor(Color.TRANSPARENT, PorterDuff.Mode.CLEAR);
        float fly = dive < 0 ? 0 : clip((t - dive) / DIVE);
        if (fly >= 1) return 1;

        float head = glide(t / DRAW) * (count + TAIL), done = t - DRAW * .86f;
        // The pen pulls the tile along a little, and when the ribbon closes, it gives way and comes back.
        int at = Math.min(count - 1, (int) head) * 2;
        float pull = hump(t / DRAW) * .03f, x = (left[at] + right[at]) / 2 - 256, y = (left[at + 1] + right[at + 1]) / 2 - 256;
        float size = TILE * dense / 512 * (1 + .07f * hump(done / 260) - .025f * hump((done - 260) / 220));
        // First back a little, then in, faster and faster.
        float eased = fly * fly * (1.9f - .9f * fly);
        float most = (float) Math.hypot(width, height) / 2 / (52 * TILE * dense / 512);
        float zoom = (float) Math.exp(Math.log(most * 1.12f) * eased) * (1 - .1f * hump(fly / .26f));
        // The middle of the upper loop comes to the middle of the screen.
        float to = soft(fly / .72f), midX = 256 + (329.5f - 256) * to, midY = 256 + (189 - 256) * to;
        turn.reset();
        turn.postTranslate(-midX, -midY);
        turn.postScale(size * zoom, size * zoom);
        turn.postRotate(-26 * soft(fly) + pull * 60 * (x / 256));
        turn.postTranslate(width / 2f + x * pull * size, height / 2f + y * pull * size);

        canvas.drawColor(Color.BLACK);
        int save = canvas.save();
        canvas.concat(turn);
        fill.setColor(ORANGE);
        canvas.drawPath(tile, fill);
        ribbon(canvas, head, t, dive);
        if (fly > 0) {
            // The loop opens like an eye.
            float open = spring(fly / .34f);
            canvas.scale(open, open, 329.5f, 189);
            canvas.drawPath(hole, clear);
        }
        canvas.restoreToCount(save);
        return fly <= 0 ? 0 : .88f + .12f * soft(fly);
    }

    /** The app as it was at the end, for when nothing should move. */
    void still(Canvas canvas, int width, int height, float dense) { draw(canvas, width, height, dense, DRAW + 400, -1); }

    private void ribbon(Canvas canvas, float head, float t, float dive) {
        float wait = t - DRAW - 420, moves = soft(wait / 500) * (dive < 0 ? 1 : 1 - soft((t - dive) / 160));
        // While the app takes longer, a swell runs along the ribbon again and again.
        float wave = (wait / 1500 % 1) * count;
        int end = Math.min(count - 1, (int) Math.ceil(head));
        boolean whole = head >= count - 1 + TAIL && moves <= 0;
        fill.setColor(CREAM);
        band(line, 0, end, head, wave, moves, whole);
        canvas.drawPath(line, fill);
        // The pen itself, and the round start. At the end both are the joint of the logo.
        cap(canvas, 0, thick(0, head, wave, moves, whole));
        cap(canvas, end, thick(end, head, wave, moves, whole));
        // Where it crosses itself it lies on top, until both are one flat shape.
        float gap = 13 * soft((head - SECOND + 46) / 40) * (1 - soft((head - SECOND - 60) / 90));
        if (gap > .05f && end > SECOND - 60) {
            int from = SECOND - 60, till = Math.min(end, SECOND + 60);
            band(over, from, till, head, wave, moves, whole);
            edge.setStrokeWidth(gap);
            int save = canvas.save();
            // Only the other one is parted by it.
            canvas.clipRect(198, 198, 314, 314);
            canvas.drawPath(over, edge);
            canvas.drawPath(over, fill);
            canvas.restoreToCount(save);
        }
    }

    /** How thick it is at a point: thin at the pen, a little too much behind it, then as it is in the logo. */
    private float thick(int i, float head, float wave, float moves, boolean whole) {
        if (whole) return 1;
        float much = .3f + .7f * spring((head - i) / TAIL);
        if (moves > 0) { float far = Math.abs(i - wave); far = Math.min(far, count - far) / 34; much += .3f * moves * (float) Math.exp(-far * far); }
        return much;
    }
    private void cap(Canvas canvas, int i, float much) {
        i *= 2;
        canvas.drawCircle((left[i] + right[i]) / 2, (left[i + 1] + right[i + 1]) / 2, (float) Math.hypot(left[i] - right[i], left[i + 1] - right[i + 1]) / 2 * much, fill);
    }
    private void band(Path path, int from, int till, float head, float wave, float moves, boolean whole) {
        path.rewind();
        for (int i = from; i <= till; i++) point(path, left, right, i, thick(i, head, wave, moves, whole), i == from);
        for (int i = till; i >= from; i--) point(path, right, left, i, thick(i, head, wave, moves, whole), false);
        path.close();
    }
    private static void point(Path path, float[] here, float[] there, int i, float much, boolean first) {
        i *= 2;
        float x = (here[i] + there[i]) / 2, y = (here[i + 1] + there[i + 1]) / 2;
        x += (here[i] - x) * much; y += (here[i + 1] - y) * much;
        if (first) path.moveTo(x, y); else path.lineTo(x, y);
    }
}
