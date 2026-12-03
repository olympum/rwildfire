// SPDX-License-Identifier: GPL-3.0-or-later
import java.io.*;
import java.util.Random;
import org.jwildfire.create.tina.base.*;
import org.jwildfire.create.tina.base.solidrender.ShadowType;
import org.jwildfire.create.tina.random.MarsagliaRandomGenerator;
import org.jwildfire.create.tina.render.FlameRendererView;
import org.jwildfire.create.tina.variation.FlameTransformationContext;

public final class SolidCameraProbe {
  public static void main(String[] args) throws Exception {
    try (DataOutputStream out = new DataOutputStream(new BufferedOutputStream(new FileOutputStream(args[0])))) {
      out.writeInt(4);
      capture(out, 0, 0, 5.4635786904430494, 0, 0, 0, 0, 0, -1);
      capture(out, 1.4227924062257775, 0, 0, 0, 0.2168, 0, 0, 0, -1);
      capture(out, 18, -23, 8, 11, 0.7, 0.06, -0.07, 0.12, -1);
      capture(out, 1.4227924062257775, 0, 0, 0, 0.2168, 0, 0, 0, 0.5);
    }
  }

  private static void capture(DataOutputStream out, double pitch, double yaw, double roll, double bank,
                              double perspective, double tx, double ty, double tz, double area) throws IOException {
    final double ppu = 78.72, cx = 0.11, cy = -0.24;
    final int width = 160, height = 120, border = 1, rw = 322, rh = 242;
    Flame f = new Flame();
    f.getSolidRenderSettings().setSolidRenderingEnabled(true);
    f.getSolidRenderSettings().setShadowType(ShadowType.OFF);
    f.setPixelsPerUnit(ppu); f.setCamZoom(1); f.setPixelsPerUnitScale(1);
    f.setCentreX(cx); f.setCentreY(cy);
    f.setCamPitch(pitch); f.setCamYaw(yaw); f.setCamRoll(roll); f.setCamBank(bank);
    f.setCamPerspective(perspective); f.setCamPosX(tx); f.setCamPosY(ty); f.setCamPosZ(tz);
    f.setCamDOF(area >= 0 ? 0.0892 : 0);
    f.setNewCamDOF(true); f.setCamDOFExponent(2); f.setCamDOFArea(Math.max(0, area));
    f.setFocusX(cx); f.setFocusY(cy); f.setFocusZ(0);
    MarsagliaRandomGenerator rng = new MarsagliaRandomGenerator();
    FlameRendererView view = new FlameRendererView(Stereo3dEye.UNSPECIFIED, f, rng,
        border, width, height, rw, rh, new FlameTransformationContext(null, rng, 0, 0), null);
    for (int v : new int[] {width, height, border, rw, rh}) out.writeInt(v);
    for (double v : new double[] {ppu, cx, cy, pitch, yaw, roll, bank, perspective, tx, ty, tz, area, cx, cy, 0}) out.writeDouble(v);
    out.writeInt(2048);
    Random points = new Random(741103597L);
    for (int i = 0; i < 2048; i++) {
      XYZPoint p = new XYZPoint();
      double scale = i < 1024 ? 1 : 4;
      p.x = cx + (points.nextDouble() - 0.5) * scale;
      p.y = cy + (points.nextDouble() - 0.5) * scale;
      p.z = (points.nextDouble() - 0.5) * scale;
      out.writeDouble(p.x); out.writeDouble(p.y); out.writeDouble(p.z);
      XYZProjectedPoint dst = new XYZProjectedPoint(0);
      boolean accepted = view.project(p, dst);
      out.writeBoolean(accepted);
      if (accepted) {
        out.writeDouble(view.getBws() * dst.x); out.writeDouble(view.getBhs() * dst.y);
        out.writeDouble(dst.z * view.getBws()); out.writeDouble(dst.dofDist);
      }
    }
  }
}
