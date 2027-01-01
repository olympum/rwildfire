import java.awt.image.BufferedImage;
import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.io.PrintStream;
import java.lang.reflect.Field;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import org.jwildfire.base.Prefs;
import org.jwildfire.create.tina.base.Flame;
import org.jwildfire.create.tina.base.raster.RasterCreator;
import org.jwildfire.create.tina.base.solidrender.ShadowCalculator;
import org.jwildfire.create.tina.io.FlameReader;
import org.jwildfire.create.tina.random.RandomGeneratorFactory;
import org.jwildfire.create.tina.random.RandomGeneratorType;
import org.jwildfire.create.tina.render.FlameRenderer;
import org.jwildfire.create.tina.render.LogDensityFilterKernelProvider;
import org.jwildfire.create.tina.render.RenderInfo;
import org.jwildfire.create.tina.render.RenderMode;
import org.jwildfire.create.tina.render.RenderedFlame;
import org.jwildfire.create.tina.render.denoiser.AIPostDenoiserType;
import org.jwildfire.create.tina.variation.RessourceManager;

/**
 * Pure in-memory JWildfire 9.20 render timing + FNV-1a-64 hash probe for tools/bench_render.py.
 * Excludes disk I/O, PNG encoding/decoding, and raster serialization from the render timer.
 */
public final class BenchRenderProbe {
  private static void clearStaticMap(Class<?> owner, String fieldName) throws Exception {
    Field field = owner.getDeclaredField(fieldName);
    field.setAccessible(true);
    Object value = field.get(null);
    if (value instanceof Map<?, ?>) {
      ((Map<?, ?>) value).clear();
    }
  }

  private static void resetStaticState() throws Exception {
    RessourceManager.clearAll();
    clearStaticMap(RessourceManager.class, "hashMap");
    RandomGeneratorFactory.cleanup();
    clearStaticMap(RandomGeneratorFactory.class, "generatorMap");
    clearStaticMap(LogDensityFilterKernelProvider.class, "filterStore");
    clearStaticMap(ShadowCalculator.class, "shadowSmoothKernelMap");
  }

  private static long fnv1a64(BufferedImage image, int width, int height, boolean withAlpha) {
    long h = 0xcbf29ce484222325L;
    final long prime = 0x100000001b3L;
    for (int y = 0; y < height; y++) {
      for (int x = 0; x < width; x++) {
        int argb = image.getRGB(x, y);
        h = (h ^ ((argb >>> 16) & 0xff)) * prime;
        h = (h ^ ((argb >>> 8) & 0xff)) * prime;
        h = (h ^ (argb & 0xff)) * prime;
        if (withAlpha) {
          h = (h ^ ((argb >>> 24) & 0xff)) * prime;
        }
      }
    }
    return h;
  }

  public static void main(String[] args) throws Exception {
    final PrintStream protoOut = new PrintStream(System.out, true, "UTF-8");
    System.setOut(System.err);
    BufferedReader reader =
        new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
    String line;
    while ((line = reader.readLine()) != null) {
      if (line.isEmpty()) {
        continue;
      }
      String[] parts = line.split("\t", -1);
      try {
        resetStaticState();
        String flamePath = parts[0];
        int width = Integer.parseInt(parts[1]);
        int height = Integer.parseInt(parts[2]);
        int quality = Integer.parseInt(parts[3]);
        long seed = Long.parseLong(parts[4]);
        boolean solid = Boolean.parseBoolean(parts[5]);

        Prefs prefs = Prefs.getPrefs();
        prefs.setTinaPreserveFreeCPUs(Integer.MAX_VALUE);
        prefs.setTinaRandomNumberGenerator(RandomGeneratorType.MARSAGLIA);
        prefs.setTinaRasterType(RasterCreator.FLOAT_INT_RASTER);
        if (prefs.getTinaRenderThreads() != 1) {
          throw new AssertionError("expected one worker");
        }
        List<Flame> flames = new FlameReader(prefs).readFlames(flamePath);
        Flame flame = flames.get(0);
        flame.setAiPostDenoiser(AIPostDenoiserType.NONE);
        flame.setSampleDensity(quality);
        flame.setPixelsPerUnitScale(
            (width / (double) flame.getWidth() + height / (double) flame.getHeight()) / 2.0);
        flame.setDeRadius(0.0);
        if (solid) {
          flame.setAntialiasAmount(0.25);
          flame.setAntialiasRadius(0.5);
        }
        RandomGeneratorFactory.getInstance(prefs, RandomGeneratorType.MARSAGLIA, 0).randomize(seed);
        boolean withAlpha = !solid && flame.isBGTransparency();
        RenderInfo info = new RenderInfo(width, height, RenderMode.PRODUCTION);
        info.setStoreRaster(false);
        FlameRenderer renderer = new FlameRenderer(flame, prefs, withAlpha, false);

        long t0 = System.nanoTime();
        RenderedFlame result = renderer.renderFlame(info);
        long t1 = System.nanoTime();
        double elapsedMs = (t1 - t0) / 1_000_000.0;
        long digest = fnv1a64(result.getImage().getBufferedImg(), width, height, withAlpha);
        protoOut.printf(Locale.ROOT, "OK\t%.3f\t%016x%n", elapsedMs, digest);
        protoOut.flush();
      } catch (Exception | AssertionError ex) {
        String msg = ex.getClass().getName() + ": " + String.valueOf(ex.getMessage());
        msg = msg.replace('\r', ' ').replace('\n', ' ').replace('\t', ' ');
        protoOut.print("ERR\t" + msg + "\n");
        protoOut.flush();
      }
    }
  }
}
