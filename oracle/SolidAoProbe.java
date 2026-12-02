// SPDX-License-Identifier: GPL-3.0-or-later
import java.io.BufferedOutputStream;
import java.io.DataOutputStream;
import java.io.FileOutputStream;
import java.util.Random;
import org.jwildfire.base.Prefs;
import org.jwildfire.base.mathlib.MathLib;
import org.jwildfire.create.tina.base.Flame;
import org.jwildfire.create.tina.base.raster.NormalsCalculator;
import org.jwildfire.create.tina.base.solidrender.AOCalculator;

public final class SolidAoProbe {
  public static void main(String[] args) throws Exception {
    Prefs.getPrefs().setTinaPreserveFreeCPUs(Integer.MAX_VALUE);
    if (Prefs.getPrefs().getTinaRenderThreads() != 1) throw new AssertionError("expected one worker");
    final int w = 322, h = 242;
    final float empty = NormalsCalculator.ZBUF_ZMIN;
    float[][] z = new float[w][h], nx = new float[w][h], ny = new float[w][h], nz = new float[w][h];
    Random rng = new Random(741103597L);
    for (int y = 0; y < h; y++) {
      for (int x = 0; x < w; x++) {
        z[x][y] = (float) ((x % 13 + y % 17) * 0.125 + rng.nextDouble() * 0.05);
        nx[x][y] = (float) (rng.nextDouble() - 0.5);
        ny[x][y] = (float) (rng.nextDouble() - 0.5);
        nz[x][y] = (float) Math.sqrt(1.0 - nx[x][y] * nx[x][y] - ny[x][y] * ny[x][y]);
        if ((x + 3 * y) % 17 == 0) z[x][y] = empty;
        if ((2 * x + y) % 19 == 0 || z[x][y] == empty) nx[x][y] = ny[x][y] = nz[x][y] = empty;
      }
    }
    try (DataOutputStream out = new DataOutputStream(new BufferedOutputStream(new FileOutputStream(args[0])))) {
      out.writeInt(w);
      out.writeInt(h);
      for (int y = 0; y < h; y++) {
        for (int x = 0; x < w; x++) {
          out.writeFloat(z[x][y]); out.writeFloat(nx[x][y]); out.writeFloat(ny[x][y]); out.writeFloat(nz[x][y]);
        }
      }
      Flame flame = new Flame();
      flame.getSolidRenderSettings().setAoSearchRadius(4.0);
      flame.getSolidRenderSettings().setAoFalloff(0.5);
      flame.getSolidRenderSettings().setAoRadiusSamples(6);
      flame.getSolidRenderSettings().setAoAzimuthSamples(7);
      for (double blur : new double[]{0.25, 1.5}) {
        flame.getSolidRenderSettings().setAoBlurRadius(blur);
        float[][] result = new float[w][h];
        new AOCalculator(flame, w, h, z, nx, ny, nz).refreshAO(result);
        for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) out.writeFloat(result[x][y]);
      }
      for (int i = 0; i < 8192; i++) {
        double arg = -(i < 4096 ? 0.6 : 20.0) * rng.nextDouble();
        out.writeDouble(arg);
        out.writeDouble(MathLib.exp(arg));
      }
    }
  }
}
