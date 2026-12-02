// SPDX-License-Identifier: GPL-3.0-or-later
import java.io.*;
import java.lang.reflect.Method;
import org.jwildfire.base.Prefs;
import org.jwildfire.create.tina.base.Flame;
import org.jwildfire.create.tina.base.raster.RasterFloatIntForSolidRendering;
import org.jwildfire.create.tina.base.raster.RasterPoint;
import org.jwildfire.create.tina.base.solidrender.*;
import org.jwildfire.create.tina.io.FlameReader;
import org.jwildfire.create.tina.random.MarsagliaRandomGenerator;
import org.jwildfire.create.tina.render.*;

public final class SolidShadingProbe {
  public static void main(String[] args) throws Exception {
    Flame flame = new FlameReader(Prefs.getPrefs()).readFlames(args[0]).get(0);
    SolidRenderSettings s = flame.getSolidRenderSettings();
    if (!s.isSolidRenderingEnabled()) throw new IllegalArgumentException("expected solid flame");
    boolean edges = args.length == 4 && args[3].equals("--edges");
    if (edges) {
      flame.setBalanceRed(0.8); flame.setBalanceGreen(1.17); flame.setBalanceBlue(0.93);
      MaterialSettings second = new MaterialSettings();
      second.setAmbient(0.81); second.setDiffuse(0.48); second.setPhong(0.9); second.setPhongSize(7.5);
      second.setPhongRed(0.6); second.setPhongGreen(0.9); second.setPhongBlue(0.34);
      second.setReflMapIntensity(0.2);
      s.getMaterials().add(second);
      s.getLights().get(0).setAzimuth(90.0);
      s.getLights().get(0).setRed(0.72);
      s.getLights().get(1).setAltitude(-55.0);
    }
    LogDensityFilter filter = new LogDensityFilter(flame, new MarsagliaRandomGenerator());
    RasterFloatIntForSolidRendering raster = new RasterFloatIntForSolidRendering();
    raster.notifyInit(new LightViewCalculator(flame));
    Method add = LogDensityFilter.class.getDeclaredMethod("addSolidColors", LogDensityPoint.class, RasterPoint.class, double.class);
    add.setAccessible(true);
    try (DataInputStream in = new DataInputStream(new BufferedInputStream(new FileInputStream(args[1])));
         DataOutputStream out = new DataOutputStream(new BufferedOutputStream(new FileOutputStream(args[2])))) {
      int w = in.readInt(), h = in.readInt(), lights = in.readInt();
      if (lights != s.getLights().size()) throw new IllegalArgumentException("light count");
      filter.setRaster(raster, w, h, 160, 120);
      doubles(out, flame.getBalanceRed(), flame.getBalanceGreen(), flame.getBalanceBlue());
      out.writeBoolean(s.isAoEnabled()); doubles(out, s.getAoIntensity(), s.getAoAffectDiffuse());
      out.writeInt(lights);
      for (DistantLight light : s.getLights()) {
        out.writeBoolean(light.isCastShadows());
        doubles(out, light.getAltitude(), light.getAzimuth(), light.getIntensity(), light.getRed(), light.getGreen(), light.getBlue());
      }
      out.writeInt(s.getMaterials().size());
      for (MaterialSettings m : s.getMaterials()) {
        if (m.getLightDiffFunc() != LightDiffFuncPreset.COSA || (m.getReflMapFilename() != null && !m.getReflMapFilename().isEmpty())) {
          throw new IllegalArgumentException("only COSA without reflection maps");
        }
        doubles(out, m.getAmbient(), m.getDiffuse(), m.getPhong(), m.getPhongSize(), m.getPhongRed(), m.getPhongGreen(), m.getPhongBlue(), m.getReflMapIntensity());
      }
      if (args.length == 4 && args[3].equals("--pixels")) {
        out.writeInt(flame.getSpatialOversampling());
        out.writeDouble(flame.getSpatialFilterRadius());
        switch (flame.getSpatialFilterKernel()) {
          case MITCHELL_SMOOTH: out.writeByte(0); break;
          case GAUSSIAN: out.writeByte(1); break;
          default: throw new IllegalArgumentException("unsupported solid pixel kernel: " + flame.getSpatialFilterKernel());
        }
        switch (flame.getBgColorType()) {
          case SINGLE_COLOR:
            out.writeInt(flame.getBgColorRed()); out.writeInt(flame.getBgColorGreen()); out.writeInt(flame.getBgColorBlue());
            break;
          case GRADIENT_2X2_C:
            if ((flame.getBgColorULRed() | flame.getBgColorULGreen() | flame.getBgColorULBlue()
                | flame.getBgColorURRed() | flame.getBgColorURGreen() | flame.getBgColorURBlue()
                | flame.getBgColorLLRed() | flame.getBgColorLLGreen() | flame.getBgColorLLBlue()
                | flame.getBgColorLRRed() | flame.getBgColorLRGreen() | flame.getBgColorLRBlue()
                | flame.getBgColorCCRed() | flame.getBgColorCCGreen() | flame.getBgColorCCBlue()) != 0) {
              throw new IllegalArgumentException("expected black gradient");
            }
            out.writeInt(0); out.writeInt(0); out.writeInt(0);
            break;
          default: throw new IllegalArgumentException("unsupported background");
        }
        if (flame.isBGTransparency() || flame.hasBGTransforms() || !flame.getBGImageFilename().isEmpty()) {
          throw new IllegalArgumentException("Transparency and background transforms/images are outside pixel replay");
        }
        doubles(out, flame.getGamma(), flame.getForegroundOpacity(), flame.getSaturation());
        boolean dof = flame.getCamDOF() > 1e-8;
        out.writeBoolean(dof);
        if (dof) {
          if (!s.getPostBokehFilterKernel().name().equals("SINEPOW15")) {
            throw new IllegalArgumentException("expected SINEPOW15 post-DOF");
          }
          doubles(out, s.getPostBokehIntensity(), s.getPostBokehBrightness(), s.getPostBokehSize(), s.getPostBokehActivation());
        }
        return;
      }
      double[] controls = {-1.0, 0.0, 0.005, 0.25, 0.995, 1.0, 1.25, 1.995, 2.0, 4.0};
      out.writeInt(w * h + controls.length * 2 + (edges ? 4 : 0));
      RasterPoint p = new RasterPoint(lights);
      for (int i = 0; i < w * h; i++) {
        in.readBoolean(); p.hasNormals = in.readBoolean(); in.readBoolean(); in.readBoolean(); p.hasShadows = in.readBoolean();
        p.solidRed = in.readDouble(); p.solidGreen = in.readDouble(); p.solidBlue = in.readDouble();
        p.nx = in.readDouble(); p.ny = in.readDouble(); p.nz = in.readDouble();
        in.readDouble(); p.ao = in.readDouble(); p.material = in.readDouble(); in.readDouble();
        for (int light = 0; light < lights; light++) p.visibility[light] = in.readDouble();
        capture(out, filter, add, p, lights, 1.0);
      }
      if (in.read() != -1) throw new IllegalArgumentException("trailing raster bytes");
      p.hasNormals = true; p.nx = 0.2; p.ny = -0.3; p.nz = -0.9327379053088815;
      p.solidRed = 43; p.solidGreen = 114; p.solidBlue = 231; p.ao = 0.21;
      for (boolean hasShadows : new boolean[] {false, true}) {
        p.hasShadows = hasShadows;
        for (int i = 0; i < lights; i++) p.visibility[i] = 0.1 + 0.15 * i;
        for (double m : controls) { p.material = m; capture(out, filter, add, p, lights, 0.375); }
      }
      if (edges) {
        // At azimuth 90 the first light reflects a tiny positive view dot.
        p.nx = p.ny = 0.0; p.nz = 1.0; p.ao = 0;
        p.solidRed = p.solidGreen = p.solidBlue = 0.0;
        p.material = 0.0; capture(out, filter, add, p, lights, 1.0);
        p.material = 1.0; capture(out, filter, add, p, lights, 1.0);
        p.material = 0.0; p.nx = 0.2; p.ny = -0.3; p.nz = -0.9327379053088815;
        p.solidRed = 43; p.solidGreen = 114; p.solidBlue = 231;
        p.ao = Double.NaN;
        capture(out, filter, add, p, lights, 1.0);
        p.hasShadows = false;
        capture(out, filter, add, p, lights, 1.0);
      }
    }
  }

  private static void capture(DataOutputStream out, LogDensityFilter filter, Method add, RasterPoint p,
                              int lights, double weight) throws Exception {
    LogDensityPoint dest = new LogDensityPoint(lights);
    dest.bgRed = 23; dest.bgGreen = 97; dest.bgBlue = 191;
    out.writeBoolean(p.hasNormals); out.writeBoolean(p.hasShadows);
    doubles(out, p.nx, p.ny, p.nz, p.solidRed, p.solidGreen, p.solidBlue,
        dest.bgRed, dest.bgGreen, dest.bgBlue, p.material, p.ao, weight);
    for (double value : p.visibility) out.writeDouble(value);
    out.writeBoolean((Boolean) add.invoke(filter, dest, p, weight));
    doubles(out, dest.solidRed, dest.solidGreen, dest.solidBlue);
  }

  private static void doubles(DataOutputStream out, double... values) throws IOException {
    for (double v : values) out.writeDouble(v);
  }
}
