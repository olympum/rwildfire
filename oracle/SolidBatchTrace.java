// SPDX-License-Identifier: GPL-3.0-or-later
package org.jwildfire.create.tina.base.raster;

import java.io.*;
import org.jwildfire.create.tina.base.Flame;
import org.jwildfire.create.tina.base.solidrender.*;
import org.jwildfire.create.tina.render.PlotSample;

// Only compiled into the isolated, instrumented oracle classpath.
final class SolidBatchTrace {
  private static DataOutputStream out;

  static void start(Flame flame, int w, int h) {
    try {
      if (out != null) throw new IllegalStateException("expected one solid raster");
      SolidRenderSettings s = flame.getSolidRenderSettings();
      if (s.getShadowType() != ShadowType.FAST || !flame.isWithShadows()) {
        throw new IllegalArgumentException("expected FAST shadows");
      }
      out = new DataOutputStream(new BufferedOutputStream(new FileOutputStream(System.getProperty("rwildfire.solid.trace"))));
      out.writeInt(w); out.writeInt(h);
      out.writeDouble(flame.getCamDOF()); out.writeInt(flame.getSpatialOversampling());
      out.writeBoolean(s.isAoEnabled());
      out.writeDouble(s.getAoSearchRadius()); out.writeDouble(s.getAoBlurRadius()); out.writeDouble(s.getAoFalloff());
      out.writeInt(s.getAoRadiusSamples()); out.writeInt(s.getAoAzimuthSamples());
      out.writeInt(s.getShadowmapSize()); out.writeDouble(flame.getPixelsPerUnitScale()); out.writeDouble(s.getShadowmapBias());
      out.writeInt(s.getLights().size());
      for (DistantLight light : s.getLights()) {
        out.writeBoolean(light.isCastShadows());
        out.writeDouble(light.getAltitude()); out.writeDouble(light.getAzimuth()); out.writeDouble(light.getShadowIntensity());
      }
    } catch (IOException e) { throw new UncheckedIOException(e); }
  }

  static void batch(int light, PlotSample[] samples, int count) {
    try {
      out.writeInt(light); out.writeInt(count);
      for (int i = 0; i < count; i++) {
        PlotSample p = samples[i];
        if (light >= 0) {
          out.writeDouble(p.x); out.writeDouble(p.y); out.writeDouble(p.z);
        } else {
          out.writeInt(p.screenX); out.writeInt(p.screenY); out.writeDouble(p.z);
          out.writeDouble(p.originalX); out.writeDouble(p.originalY); out.writeDouble(p.originalZ);
          out.writeDouble(p.r); out.writeDouble(p.g); out.writeDouble(p.b);
          out.writeDouble(p.material); out.writeDouble(p.dofDist); out.writeBoolean(p.receiveOnlyShadows);
        }
      }
    } catch (IOException e) { throw new UncheckedIOException(e); }
  }

  static void finish() {
    try { out.writeInt(-2); out.close(); }
    catch (IOException e) { throw new UncheckedIOException(e); }
  }
}
