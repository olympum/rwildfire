// SPDX-License-Identifier: GPL-3.0-or-later
import java.io.*;
import java.lang.reflect.Field;
import java.util.Random;
import org.jwildfire.base.Prefs;
import org.jwildfire.create.tina.base.*;
import org.jwildfire.create.tina.base.solidrender.*;
import org.jwildfire.create.tina.random.MarsagliaRandomGenerator;
import org.jwildfire.create.tina.render.*;
import org.jwildfire.create.tina.variation.FlameTransformationContext;

public final class SolidPlotProbe extends DefaultRenderIterationState {
  private PlotSample camera;

  private SolidPlotProbe(FlameRenderer renderer, RenderPacket packet, FlameTransformationContext ctx,
                         MarsagliaRandomGenerator rng) {
    super(null, renderer, packet, packet.getFlame().getFirstLayer(), ctx, rng, false);
    p = new XYZPoint();
  }

  @Override protected void applySamplesToRaster() {
    if (plotBufferIdx != 1) throw new AssertionError("expected one camera sample");
    camera = plotBuffer[0];
    plotBufferIdx = 0;
  }

  private void capture(DataOutputStream out, XYZPoint point, boolean receiver) throws IOException {
    out.writeDouble(point.x); out.writeDouble(point.y); out.writeDouble(point.z);
    out.writeBoolean(point.doHide); out.writeBoolean(receiver);
    camera = null;
    p.receiveOnlyShadows = receiver;
    projector.projectPoint(point);
    int count = shadowMapPlotBufferIdx[0];
    if (count > 1) throw new AssertionError("expected at most one light sample");
    out.writeBoolean(count == 1);
    if (count == 1) {
      PlotSample light = shadowMapPlotBuffer[0][0];
      out.writeDouble(light.x); out.writeDouble(light.y); out.writeDouble(light.z);
    }
    shadowMapPlotBufferIdx[0] = 0;
    out.writeBoolean(camera != null);
    if (camera != null) {
      out.writeInt(camera.screenX); out.writeInt(camera.screenY); out.writeDouble(camera.z);
    }
  }

  private static void setRasterDimension(FlameRenderer renderer, String name, int value) throws Exception {
    Field field = FlameRenderer.class.getDeclaredField(name);
    field.setAccessible(true);
    field.setInt(renderer, value);
  }

  public static void main(String[] args) throws Exception {
    Flame flame = new Flame();
    SolidRenderSettings solid = flame.getSolidRenderSettings();
    solid.setSolidRenderingEnabled(true);
    solid.setShadowType(ShadowType.FAST);
    solid.getLights().clear();
    DistantLight light = new DistantLight();
    light.setAltitude(34); light.setAzimuth(110); light.setCastShadows(true);
    solid.getLights().add(light);
    flame.setPixelsPerUnit(78.72); flame.setPixelsPerUnitScale(1); flame.setCamZoom(1);
    flame.setCentreX(0.11); flame.setCentreY(-0.24);
    flame.setCamPitch(1.4227924062257775); flame.setCamPerspective(0.2168);
    FlameRenderer renderer = new FlameRenderer(flame, Prefs.getPrefs(), false, false);
    // Synthetic control: the ordinary solid renderer clears both AA settings.
    flame.setAntialiasAmount(0.25); flame.setAntialiasRadius(0.5);
    setRasterDimension(renderer, "rasterWidth", 322); setRasterDimension(renderer, "rasterHeight", 242);
    MarsagliaRandomGenerator rng = new MarsagliaRandomGenerator();
    rng.randomize(741103597L);
    FlameTransformationContext ctx = new FlameTransformationContext(renderer, rng, 0, 0);
    FlameRendererView view = new FlameRendererView(Stereo3dEye.UNSPECIFIED, flame, rng, 1, 160, 120, 322, 242, ctx, null);
    SolidPlotProbe probe = new SolidPlotProbe(renderer, new RenderPacket(flame, view), ctx, rng);
    Random points = new Random(741103597L);
    try (DataOutputStream out = new DataOutputStream(new BufferedOutputStream(new FileOutputStream(args[0])))) {
      out.writeInt(4096);
      for (int i = 0; i < 4096; i++) {
        double scale = i < 2048 ? 1 : 5;
        XYZPoint point = new XYZPoint();
        point.x = 0.11 + (points.nextDouble() - 0.5) * scale;
        point.y = -0.24 + (points.nextDouble() - 0.5) * scale;
        point.z = (points.nextDouble() - 0.5) * scale;
        point.doHide = i % 17 == 0;
        probe.capture(out, point, i % 13 == 0);
      }
      out.writeDouble(rng.random());
    }
  }
}
