// SPDX-License-Identifier: GPL-3.0-or-later
import java.io.*;
import java.nio.charset.StandardCharsets;
import org.jwildfire.create.tina.base.*;
import org.jwildfire.create.tina.random.MarsagliaRandomGenerator;
import org.jwildfire.create.tina.variation.FlameTransformationContext;
import org.jwildfire.create.tina.variation.mesh.Strange3DFunc;

public class StrangeAttractorProbe {
  public static void main(String[] args) throws Exception {
    Strange3DFunc f = new Strange3DFunc();
    String[] formulas = {"(1/param_b - param_a)*x +z + x*y", "-param_b*y -x*x", "-x -param_c*z"};
    for (int i=0;i<3;i++) f.setRessource("xyz".charAt(i)+"formula", formulas[i].getBytes(StandardCharsets.US_ASCII));
    String[] keys = {"steps","radius","stepTime","facets","start_x","start_y","start_z","warmup","param_a","param_b","param_c"};
    double[] values = {5,Double.parseDouble(args[1]),0.03,3,0.1,0,0,1000,-0.21700000000000003,0.2692,1.1};
    for (int i=0;i<keys.length;i++) f.setParameter(keys[i],values[i]);
    MarsagliaRandomGenerator rng = new MarsagliaRandomGenerator();
    rng.randomize(741103597L);
    Flame flame = new Flame();
    org.jwildfire.create.tina.render.FlameRenderer renderer = new org.jwildfire.create.tina.render.FlameRenderer(flame, org.jwildfire.base.Prefs.getPrefs(), false, true);
    FlameTransformationContext ctx = new FlameTransformationContext(renderer,rng,0,0);
    Layer layer = flame.getFirstLayer();
    XForm xform = new XForm();
    f.init(ctx,layer,xform,1.0);
    try (DataOutputStream out = new DataOutputStream(new BufferedOutputStream(new FileOutputStream(args[0])))) {
      for (int i=0;i<8192;i++) {
        XYZPoint dst = new XYZPoint();
        f.transform(ctx,xform,new XYZPoint(),dst,1.0);
        out.writeDouble(dst.x); out.writeDouble(dst.y); out.writeDouble(dst.z);
      }
      out.writeDouble(rng.random());
    }
  }
}
