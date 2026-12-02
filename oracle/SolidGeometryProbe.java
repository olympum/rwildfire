// SPDX-License-Identifier: GPL-3.0-or-later
import java.io.BufferedOutputStream;
import java.io.DataOutputStream;
import java.io.FileOutputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.Random;
import org.jwildfire.base.Prefs;
import org.jwildfire.create.tina.base.Flame;
import org.jwildfire.create.tina.base.raster.RasterFloatIntForSolidRendering;
import org.jwildfire.create.tina.base.raster.RasterPoint;
import org.jwildfire.create.tina.base.solidrender.ShadowType;
import org.jwildfire.create.tina.render.PlotSample;
import org.jwildfire.create.tina.render.ZBufferSample;

public final class SolidGeometryProbe {
  private static final int WIDTH = 41, HEIGHT = 33;

  public static void main(String[] args) throws Exception {
    Prefs.getPrefs().setTinaPreserveFreeCPUs(Integer.MAX_VALUE);
    Flame flame = new Flame();
    flame.getSolidRenderSettings().setSolidRenderingEnabled(true);
    flame.getSolidRenderSettings().setAoEnabled(false);
    flame.getSolidRenderSettings().setShadowType(ShadowType.OFF);
    RasterFloatIntForSolidRendering raster = new RasterFloatIntForSolidRendering();
    raster.allocRaster(flame, WIDTH, HEIGHT, 1, 20.0);
    Random random = new Random(741103597L);
    List<PlotSample> samples = new ArrayList<>();
    for (int y = 0; y < HEIGHT; y++) {
      for (int x = 0; x < WIDTH; x++) {
        if (x >= 20 && random.nextInt(4) == 0) continue;
        double ox = x + random.nextDouble() * 0.3;
        double oy = y + random.nextDouble() * 0.2;
        double oz = random.nextDouble() * 4.0 - 2.0;
        if (x < 6 && y < 6) { ox = 1.0; oy = 1.0; oz = 1.0; }
        samples.add(sample(x, y, -2.0, ox + 40.0, oy, oz));
        samples.add(sample(x, y, 2.0, ox, oy, oz));
        samples.add(sample(x, y, Math.nextUp(2.0), ox, oy, oz + 80.0));
        samples.add(sample(x, y, 1.0, ox, oy + 50.0, oz));
      }
    }
    PlotSample[] batch = samples.toArray(new PlotSample[0]);
    raster.addSamples(batch, batch.length);
    raster.finalizeRaster();
    try (DataOutputStream out = new DataOutputStream(new BufferedOutputStream(new FileOutputStream(args[0])))) {
      out.writeInt(WIDTH);
      out.writeInt(HEIGHT);
      out.writeInt(batch.length);
      for (PlotSample p : batch) {
        out.writeInt(p.screenX);
        out.writeInt(p.screenY);
        out.writeDouble(p.z);
        out.writeDouble(p.originalX);
        out.writeDouble(p.originalY);
        out.writeDouble(p.originalZ);
      }
      ZBufferSample depth = new ZBufferSample();
      RasterPoint point = new RasterPoint(0);
      for (int y = 0; y < HEIGHT; y++) {
        for (int x = 0; x < WIDTH; x++) {
          raster.readZBuffer(x, y, depth);
          raster.readRasterPoint(x, y, point);
          out.writeBoolean(depth.hasZ);
          out.writeFloat((float) depth.z);
          out.writeBoolean(point.hasNormals);
          out.writeFloat((float) point.nx);
          out.writeFloat((float) point.ny);
          out.writeFloat((float) point.nz);
        }
      }
    }
  }

  private static PlotSample sample(int x, int y, double z, double ox, double oy, double oz) {
    PlotSample p = new PlotSample();
    p.screenX = x;
    p.screenY = y;
    p.z = z;
    p.originalX = ox;
    p.originalY = oy;
    p.originalZ = oz;
    return p;
  }
}
