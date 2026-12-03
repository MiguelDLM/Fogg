package com.example.dialsender.views;

import static org.junit.Assert.assertTrue;

import android.graphics.RectF;

import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;

/**
 * Where the pet goes in the steps gauge (StatusFragment), in the three gauge styles, for the hero card
 * at several densities and with every sprite shape: inside the arc's inner circle, clear of the ring,
 * above the step count, and big enough to see.
 */
@RunWith(RobolectricTestRunner.class)
public class GaugeViewPetTest {

    /** Native sizes of Magdymon's sprites (assets/pets/magdymon): egg, baby, child, teen, adult. */
    private static final int[][] SPRITES = { { 30, 33 }, { 53, 26 }, { 46, 29 }, { 79, 43 }, { 74, 66 }, { 86, 69 } };
    /** The card's gauge is 220 dp tall and as wide as the card: phones at 2x, 2.625x and 3x. */
    private static final int[][] VIEWS = { { 650, 440 }, { 900, 578 }, { 1000, 660 }, { 1300, 660 } };

    @Test
    public void thePetStandsInsideTheArcAboveTheSteps() {
        for (String style : new String[] { GaugeView.STYLE_A, GaugeView.STYLE_B, GaugeView.STYLE_C }) {
            for (int[] v : VIEWS) {
                GaugeView.Geometry g = GaugeView.Geometry.of(v[0], v[1], style);
                float r = g.oval.width() / 2f - g.stroke / 2f, cx = g.oval.centerX(), cy = g.oval.centerY();
                for (int[] s : SPRITES) {
                    RectF rect = GaugeView.imageRect(g, s[0], s[1]);
                    String at = style + " " + v[0] + "x" + v[1] + " sprite " + s[0] + "x" + s[1] + ": " + rect;
                    assertTrue(at + " drawn", rect.width() > 0 && rect.height() > 0);
                    assertTrue(at + " above the steps (" + g.textY + ")", rect.bottom <= g.textY);
                    for (float[] c : new float[][] { { rect.left, rect.top }, { rect.right, rect.top },
                            { rect.left, rect.bottom }, { rect.right, rect.bottom } }) {
                        double d = Math.hypot(c[0] - cx, c[1] - cy);
                        assertTrue(at + " corner inside the ring: " + d + " < " + (r - g.stroke), d < r - g.stroke);
                    }
                    assertTrue(at + " big enough to see", rect.height() >= v[1] * 0.12f);
                    assertTrue(at + " keeps its shape", Math.abs(rect.width() / rect.height() - s[0] / (float) s[1]) < 0.01f);
                }
            }
        }
    }
}
