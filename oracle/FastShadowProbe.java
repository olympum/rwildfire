// SPDX-License-Identifier: GPL-3.0-or-later
import java.io.BufferedOutputStream;
import java.io.DataOutputStream;
import java.io.FileOutputStream;
import java.util.Random;
import org.jwildfire.create.tina.base.Flame;
import org.jwildfire.create.tina.base.raster.RasterPoint;
import org.jwildfire.create.tina.base.solidrender.DistantLight;
import org.jwildfire.create.tina.base.solidrender.ShadowCalculator;
import org.jwildfire.create.tina.base.solidrender.ShadowType;
import org.jwildfire.create.tina.render.LightViewCalculator;
import org.jwildfire.create.tina.render.PlotSample;

public final class FastShadowProbe {
  public static void main(String[] args) throws Exception {
    try (DataOutputStream out = new DataOutputStream(new BufferedOutputStream(new FileOutputStream(args[0])))) {
      out.writeInt(6);
      capture(out, 64, 0, 0);
      capture(out, 40960, 0, 0);
      capture(out, 40961, 0, 0);
      capture(out, 40962, 0, 0);
      capture(out, 49152, 27.20941437, 112.381);
      capture(out, 49152, -24.51948574, -17.45429641);
    }
  }

  private static void capture(DataOutputStream out, int count, double altitude, double azimuth) throws Exception {
    boolean controlled = altitude == 0;
    int mapSize = controlled ? 32 : 2048;
    double scale = controlled ? 1 : 0.2;
    double intensity = controlled ? 0.625 : 1;
    double bias = 0.01;
    Flame flame = new Flame();
    flame.setPixelsPerUnitScale(scale);
    flame.getSolidRenderSettings().setShadowType(ShadowType.FAST);
    flame.getSolidRenderSettings().setShadowmapSize(mapSize);
    flame.getSolidRenderSettings().setShadowmapBias(bias);
    flame.getSolidRenderSettings().getLights().clear();
    DistantLight light = new DistantLight(), fill = new DistantLight();
    light.setAltitude(altitude);
    light.setAzimuth(azimuth);
    light.setCastShadows(true);
    light.setShadowIntensity(intensity);
    fill.setCastShadows(false);
    flame.getSolidRenderSettings().getLights().add(light);
    flame.getSolidRenderSettings().getLights().add(fill);
    LightViewCalculator view = new LightViewCalculator(flame);
    Random rng = new Random(741103597L);
    int nr = controlled ? 7 : 2048;
    float[][] ox = new float[nr][1], oy = new float[nr][1], oz = new float[nr][1];
    if (controlled) {
      ox[0][0] = 0; oz[0][0] = 0;
      ox[1][0] = 0; oz[1][0] = -1;
      ox[2][0] = 2; oz[2][0] = 0;
      ox[3][0] = 8; oz[3][0] = 0;
      ox[4][0] = -Float.MAX_VALUE;
      ox[5][0] = 0; oz[5][0] = -0.009f;
      ox[6][0] = 0; oz[6][0] = -0.011f;
    } else {
      for (int i = 0; i < nr; i++) {
        ox[i][0] = (float) (rng.nextDouble() * 6 - 3);
        oy[i][0] = (float) (rng.nextDouble() * 6 - 3);
        oz[i][0] = (float) (rng.nextDouble() * 4 - 2);
      }
    }
    ShadowCalculator shadows = new ShadowCalculator(nr, 1, ox, oy, oz, nr, flame);
    shadows.setLightViewCalculator(view);
    out.writeInt(mapSize); out.writeDouble(scale); out.writeDouble(altitude); out.writeDouble(azimuth);
    out.writeDouble(intensity); out.writeDouble(bias); out.writeInt(count); out.writeInt(nr);
    PlotSample[] batch = new PlotSample[8192];
    int n = 0;
    for (int i = 0; i < count; i++) {
      double x, y, z;
      if (controlled) {
        x = i == 0 ? -3 : i == 1 ? 3 : i == 40961 ? 2 : 0;
        y = i == 0 ? -3 : i == 1 ? 3 : 0;
        z = i >= 40960 ? 10 : 0;
      } else {
        x = rng.nextDouble() * 6 - 3; y = rng.nextDouble() * 6 - 3; z = rng.nextDouble() * 4 - 2;
      }
      PlotSample p = new PlotSample();
      p.set(view.applyLightProjectionX(0, x, y, z), view.applyLightProjectionY(0, x, y, z), view.applyLightProjectionZ(0, x, y, z));
      out.writeDouble(x); out.writeDouble(y); out.writeDouble(z);
      out.writeDouble(p.x); out.writeDouble(p.y); out.writeDouble(p.z);
      batch[n++] = p;
      if (n == batch.length) {
        shadows.addShadowMapSamples(0, batch, n);
        n = 0;
      }
    }
    if (n > 0) shadows.addShadowMapSamples(0, batch, n);
    shadows.accelerateShadows();
    RasterPoint bin = new RasterPoint(2);
    for (int i = 0; i < nr; i++) {
      shadows.calcShadows(i, 0, bin);
      if (controlled) {
        boolean shaded = (count > 40960 && (i == 1 || i == 6)) || (count > 40961 && i == 2);
        if (bin.visibility[0] != (shaded ? 0.375 : 1.0)) throw new AssertionError("invalid control at " + count + "/" + i);
      }
      out.writeFloat(ox[i][0]); out.writeFloat(oy[i][0]); out.writeFloat(oz[i][0]);
      out.writeDouble(bin.visibility[0]); out.writeDouble(bin.visibility[1]);
    }
  }
}
