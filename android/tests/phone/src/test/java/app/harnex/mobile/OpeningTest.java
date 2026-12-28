package app.harnex.mobile;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.graphics.PorterDuff;
import android.graphics.PorterDuffXfermode;
import java.io.File;
import java.io.FileOutputStream;
import org.junit.Assume;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.annotation.Config;
import org.robolectric.annotation.GraphicsMode;

/** The opening, drawn by the same code as on a phone. With -Dframes=FOLDER every picture of it is kept. */
@RunWith(RobolectricTestRunner.class)
@Config(sdk = 34)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
public class OpeningTest {
    private static Opening opening() throws Exception { return new Opening(RuntimeEnvironment.getApplication().getResources().openRawResource(R.raw.ribbon)); }

    @Test public void at_rest_it_is_the_logo() throws Exception {
        File logo = new File(System.getProperty("logo", "../../../brand/icon.png"));
        Bitmap real = BitmapFactory.decodeFile(logo.getPath());
        // The picture of the logo has a margin: 512 units are 476 of its 512 pixels.
        float dense = 476f / Opening.TILE;
        Bitmap mine = Bitmap.createBitmap(real.getWidth(), real.getHeight(), Bitmap.Config.ARGB_8888);
        opening().still(new Canvas(mine), mine.getWidth(), mine.getHeight(), dense);
        int off = 0, looked = 0;
        for (int y = 0; y < mine.getHeight(); y++) for (int x = 0; x < mine.getWidth(); x++) {
            int a = real.getPixel(x, y), b = mine.getPixel(x, y);
            if (Color.alpha(a) < 255) continue;
            looked++;
            if (Math.abs(Color.red(a) - Color.red(b)) + Math.abs(Color.green(a) - Color.green(b)) + Math.abs(Color.blue(a) - Color.blue(b)) > 260) off++;
        }
        System.out.println("OPENING differs in " + off + " of " + looked + " pixels");
        assertTrue(looked > 200_000);
        assertTrue(off < 40);
    }

    @Test public void it_ends_with_nothing_over_the_app() throws Exception {
        Opening opening = opening();
        for (int[] size : new int[][]{{1080, 2400}, {720, 1280}, {2400, 1080}, {1600, 2560}}) {
            Bitmap all = Bitmap.createBitmap(size[0] / 4, size[1] / 4, Bitmap.Config.ARGB_8888);
            float seen = opening.draw(new Canvas(all), all.getWidth(), all.getHeight(), 2.75f / 4, 950 + Opening.DIVE * .985f, 950);
            assertTrue(seen > .9f);
            int left = 0;
            for (int y = 0; y < all.getHeight(); y++) for (int x = 0; x < all.getWidth(); x++) if (Color.alpha(all.getPixel(x, y)) > 0) left++;
            assertEquals(size[0] + " by " + size[1], 0, left);
        }
    }

    @Test public void frames() throws Exception {
        String to = System.getProperty("frames", "");
        Assume.assumeTrue(!to.isEmpty() && !to.startsWith("$"));
        Opening opening = opening();
        Bitmap app = BitmapFactory.decodeFile(System.getProperty("behind"));
        int width = app.getWidth(), height = app.getHeight();
        float dense = width / 393f, dive = Float.parseFloat(System.getProperty("dive", "950"));
        Paint under = new Paint(Paint.FILTER_BITMAP_FLAG);
        under.setXfermode(new PorterDuffXfermode(PorterDuff.Mode.DST_OVER));
        for (int i = 0; ; i++) {
            float t = i * 1000 / 60f;
            Bitmap shot = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
            Canvas canvas = new Canvas(shot);
            float scale = opening.draw(canvas, width, height, dense, t, t >= dive ? dive : -1);
            Matrix place = new Matrix();
            place.postScale(scale, scale, width / 2f, height / 2f);
            canvas.drawBitmap(app, place, under);
            canvas.drawColor(Color.BLACK, PorterDuff.Mode.DST_OVER);
            try (FileOutputStream out = new FileOutputStream(String.format("%s/%04d.png", to, i))) { shot.compress(Bitmap.CompressFormat.PNG, 100, out); }
            shot.recycle();
            if (t > dive + Opening.DIVE + 60) return;
        }
    }
}
