import java.util.List;
import org.jwildfire.base.Prefs;
import org.jwildfire.create.tina.base.Flame;
import org.jwildfire.create.tina.base.XForm;
import org.jwildfire.create.tina.io.FlameReader;
import org.jwildfire.create.tina.io.FlameWriter;

public final class DocumentInteropProbe {
  private static Flame read(String path) throws Exception {
    List<Flame> flames = new FlameReader(Prefs.getPrefs()).readFlames(path);
    if (flames.size() != 1) throw new AssertionError("expected one flame: " + path);
    return flames.get(0);
  }

  public static void main(String[] args) throws Exception {
    if (args.length == 3 && args[0].equals("write")) {
      new FlameWriter().writeFlame(read(args[1]), args[2]);
    } else if ((args.length == 4 || args.length == 6) && args[0].equals("verify")) {
      double expectedX = args.length == 6 ? Double.parseDouble(args[4]) : 0.125;
      double expectedY = args.length == 6 ? Double.parseDouble(args[5]) : -0.375;
      Flame before = read(args[1]);
      Flame after = read(args[2]);
      Flame undone = read(args[3]);
      boolean solid = before.getSolidRenderSettings().isSolidRenderingEnabled();
      for (Flame flame : new Flame[] {before, after, undone}) {
        if (flame.getSolidRenderSettings().isSolidRenderingEnabled() != solid
            || flame.getLayers().size() != 1) throw new AssertionError("layout changed");
      }
      XForm a = before.getFirstLayer().getXForms().get(0);
      XForm b = after.getFirstLayer().getXForms().get(0);
      XForm c = undone.getFirstLayer().getXForms().get(0);
      if (b.getXYCoeff20() != expectedX || b.getXYCoeff21() != expectedY
          || (a.getXYCoeff20() == expectedX && a.getXYCoeff21() == expectedY)
          || a.getXYCoeff20() != c.getXYCoeff20() || a.getXYCoeff21() != c.getXYCoeff21()) {
        throw new AssertionError("unexpected edited or undone coordinates");
      }
      System.out.println((solid ? "solid" : "ordinary") + ": Java reopened edited and undone document");
    } else {
      throw new IllegalArgumentException("write INPUT OUTPUT | verify ORIGINAL EDITED UNDONE [X Y]");
    }
  }
}
