import java.io.PrintWriter;
import java.nio.charset.StandardCharsets;
import java.util.*;
import org.jwildfire.base.Prefs;
import org.jwildfire.create.tina.base.*;
import org.jwildfire.create.tina.base.raster.*;
import org.jwildfire.create.tina.io.FlameReader;
import org.jwildfire.create.tina.palette.RGBColor;
import org.jwildfire.create.tina.random.MarsagliaRandomGenerator;
import org.jwildfire.create.tina.render.*;
import org.jwildfire.create.tina.variation.*;

public class SceneV1Probe {
  public static void main(String[] args) throws Exception {
    boolean orbitOnly = args.length == 3 && "orbit-only".equals(args[2]);
    Flame f = new FlameReader(Prefs.getPrefs()).readFlames(args[0]).get(0);
    Layer layer = f.getFirstLayer();
    List<XForm> xf = layer.getXForms();
    int w = f.getWidth()*2, h = f.getHeight()*2;
    f.setPixelsPerUnitScale(2.0);
    f.setAntialiasAmount(0.0);
    MarsagliaRandomGenerator rng = new MarsagliaRandomGenerator();
    rng.randomize(741103597L);
    FlameTransformationContext ctx = new FlameTransformationContext(null, rng, 0, 0);
    ctx.setPreserveZCoordinate(f.isPreserveZ());
    layer.refreshModWeightTables(ctx);
    FlameRendererView view = new FlameRendererView(Stereo3dEye.UNSPECIFIED, f, rng, 0, w, h, w, h, ctx, null);
    PrintWriter out = new PrintWriter(args[1], StandardCharsets.UTF_8.name());
    out.printf(Locale.ROOT,"scene %d %d %s %s %s %s %s %s %s %s%n",f.getWidth(),f.getHeight(),f.getPixelsPerUnit(),f.getCamZoom(),f.getCentreX(),f.getCentreY(),f.getBrightness(),f.getGamma(),f.getGammaThreshold(),f.getCamRoll());
    out.printf(Locale.ROOT, "camera %s %s %s %d%n", f.getCamPitch(), f.getCamYaw(), f.getCamPerspective(), f.is3dProjectionRequired() ? 1 : 0);
    for (XForm x : xf) {
      out.printf(Locale.ROOT,"xform %s %s %s %s %s %s %s %s %s%n",x.getWeight(),x.getColor(),x.getColorSymmetry(),x.getXYCoeff00(),x.getXYCoeff01(),x.getXYCoeff10(),x.getXYCoeff11(),x.getXYCoeff20(),x.getXYCoeff21());
      for (Variation v : x.getVariations()) {
        String name = v.getFunc().getName();
        int priority = name.equals("prepost_mobius") ? 2 : (name.equals("pre_blur") || name.equals("pre_crop") || name.equals("pre_curl")) ? -1 : (name.equals("post_crop") || name.equals("flatten")) ? 1 : 0;
        if (v.getPriority() != priority || v.getFunc().getPriority() != priority) {
          throw new AssertionError("unexpected priority for " + name);
        }
        out.printf(Locale.ROOT, "variation %s %s", name, v.getAmount());
        int paramCount = name.equals("nBlur") ? 9 : (name.equals("splits") || name.equals("pre_crop") || name.equals("post_crop")) ? 6 : (name.equals("pdj") || name.equals("waves2")) ? 4 : name.equals("mobius") ? 8 : (name.equals("rectangles") || name.equals("fan2") || name.equals("julian") || name.equals("curl") || name.equals("pre_curl") || name.equals("line")) ? 2 : (name.equals("curl3D") || name.equals("scry2")) ? 3 : (name.equals("julia3D") || name.equals("elliptic") || name.equals("radial_blur")) ? 1 : 0;
        if (paramCount > 0) {
          Object[] params = v.getFunc().getParameterValues();
          if (params.length != paramCount) throw new AssertionError("unexpected parameter count for " + name);
          for (Object param : params) out.print(" " + param);
        }
        out.println();
      }
      out.println("end-xform");
    }
    for(int i=0;i<256;i++) { RGBColor c=layer.getPalette().getColor(i); out.printf(Locale.ROOT,"palette %d %d %d%n",c.getRed(),c.getGreen(),c.getBlue()); }
    XYZPoint p=new XYZPoint(), aff=new XYZPoint(), var=new XYZPoint();
    p.x=2.0*rng.random()-1.0; p.y=2.0*rng.random()-1.0; p.color=rng.random(); p.material=rng.random();
    XForm current=xf.get(0); current.transformPoint(ctx,aff,var,p,p);
    for (int i=0;i<=Constants.INITIAL_ITERATIONS;i++) {
      current=current.getNextAppliedXFormTable()[rng.random(Constants.NEXT_APPLIED_XFORM_TABLE_SIZE)];
      current.transformPoint(ctx,aff,var,p,p);
    }
    if (orbitOnly) {
      current = current.getNextAppliedXFormTable()[rng.random(Constants.NEXT_APPLIED_XFORM_TABLE_SIZE)];
      current.transformPoint(ctx, aff, var, p, p);
      out.printf(Locale.ROOT, "orbit %s %s %s%n", p.x, p.y, p.z);
      out.close();
      if (out.checkError()) throw new AssertionError("orbit write failed");
      return;
    }
    RasterFloatInt raster=new RasterFloatInt(); raster.allocRaster(f,w,h,1,1.0);
    XYZProjectedPoint prj=new XYZProjectedPoint(0);
    PlotSample s=new PlotSample(); PlotSample[] samples={s};
    Set<Integer> bins=new TreeSet<>();
    XYZPoint plot = new XYZPoint();
    if (f.is3dProjectionRequired()) {
      for (double depth : new double[]{-0.5, 0.0, 0.5, 1.0, 2.0}) {
        for (double[] xy : new double[][]{{0.0, 0.0}, {1.0, -1.0}, {-1.0, 1.0}, {4.0, 0.0}}) {
          plot.x = xy[0]; plot.y = xy[1]; plot.z = depth;
          int[] pixel = pixel(view, plot, prj, w, h);
          out.printf(Locale.ROOT, "project %s %s %s %d %d%n", xy[0], xy[1], depth, pixel[0], pixel[1]);
        }
      }
      // Near TINA0026's camera axis (camera z ~= 2): without the depth guard
      // this point would be reflected back onto the raster.
      plot.x = 0.243; plot.y = 1.535; plot.z = 1.259;
      int[] pixel = pixel(view, plot, prj, w, h);
      out.printf(Locale.ROOT, "project 0.243 1.535 1.259 %d %d%n", pixel[0], pixel[1]);
    }
    for (int i=0;i<256;i++) {
      current=current.getNextAppliedXFormTable()[rng.random(Constants.NEXT_APPLIED_XFORM_TABLE_SIZE)];
      current.transformPoint(ctx,aff,var,p,p);
      plot.assign(p);
      int[] pixel = pixel(view, plot, prj, w, h);
      int px = pixel[0], py = pixel[1];
      out.printf(Locale.ROOT,"point %d %s %s %s %s %d %d%n",xf.indexOf(current),p.x,p.y,p.z,p.color,px,py);
      if(px>=0) {
        s.screenX=px; s.screenY=py; s.r=p.redColor; s.g=p.greenColor; s.b=p.blueColor;
        raster.addSamples(samples,1); bins.add(py*w+px);
      }
    }
    RasterPoint rp=new RasterPoint(0);
    for(int k:bins) {
      raster.readRasterPoint(k%w,k/w,rp);
      out.printf(Locale.ROOT,"bin %d %d %s %s %s%n",k,rp.count,rp.red,rp.green,rp.blue);
    }
    out.close();
    if(out.checkError()) throw new AssertionError("trace write failed");
  }

  private static int[] pixel(FlameRendererView view, XYZPoint plot, XYZProjectedPoint prj, int w, int h) {
    if (!plot.doHide && view.project(plot, prj)) {
      int x = (int)(view.getBws()*prj.x+0.5), y = (int)(view.getBhs()*prj.y+0.5);
      if (x >= 0 && x < w && y >= 0 && y < h) return new int[]{x, y};
    }
    return new int[]{-1, -1};
  }
}
