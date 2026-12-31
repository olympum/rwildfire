import java.awt.image.BufferedImage;
import java.io.BufferedOutputStream;
import java.io.BufferedReader;
import java.io.DataOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStreamReader;
import java.io.PrintStream;
import java.lang.reflect.Field;
import java.nio.charset.StandardCharsets;
import java.util.Map;
import javax.imageio.ImageIO;
import javax.xml.parsers.DocumentBuilderFactory;
import org.w3c.dom.Element;
import org.jwildfire.base.Prefs;
import org.jwildfire.create.tina.base.Flame;
import org.jwildfire.create.tina.base.raster.AbstractRaster;
import org.jwildfire.create.tina.base.raster.RasterCreator;
import org.jwildfire.create.tina.base.raster.RasterFloatInt;
import org.jwildfire.create.tina.base.raster.RasterFloatIntForSolidRendering;
import org.jwildfire.create.tina.base.solidrender.ShadowCalculator;
import org.jwildfire.create.tina.io.FlameReader;
import org.jwildfire.create.tina.random.RandomGeneratorFactory;
import org.jwildfire.create.tina.random.RandomGeneratorType;
import org.jwildfire.base.Tools;
import org.jwildfire.create.tina.render.denoiser.AIPostDenoiserType;
import org.jwildfire.create.tina.render.FlameRenderer;
import org.jwildfire.create.tina.render.LogDensityFilterKernelProvider;
import org.jwildfire.create.tina.render.RenderInfo;
import org.jwildfire.create.tina.render.RenderMode;
import org.jwildfire.create.tina.render.RenderedFlame;
import org.jwildfire.create.tina.base.raster.RasterPoint;
import org.jwildfire.create.tina.variation.RessourceManager;

public final class WholeRenderProbe {
  public static void main(String[] args) throws Exception {
    if (args.length == 1 && "--server".equals(args[0])) {
      runServer();
      return;
    }
    runOne(args);
  }

  private static void clearStaticMap(Class<?> owner, String fieldName) throws Exception {
    Field field = owner.getDeclaredField(fieldName);
    field.setAccessible(true);
    Object value = field.get(null);
    if (!(value instanceof Map<?, ?>)) {
      throw new IllegalStateException("expected Map for " + owner.getName() + "." + fieldName);
    }
    ((Map<?, ?>) value).clear();
  }

  private static void resetStaticState() throws Exception {
    RessourceManager.clearAll();
    clearStaticMap(RessourceManager.class, "hashMap");
    RandomGeneratorFactory.cleanup();
    clearStaticMap(RandomGeneratorFactory.class, "generatorMap");
    clearStaticMap(LogDensityFilterKernelProvider.class, "filterStore");
    clearStaticMap(ShadowCalculator.class, "shadowSmoothKernelMap");
  }

  private static void runServer() throws Exception {
    final PrintStream protoOut = new PrintStream(System.out, true, "UTF-8");
    System.setOut(System.err);
    BufferedReader reader = new BufferedReader(
        new InputStreamReader(System.in, StandardCharsets.UTF_8));
    String line;
    while ((line = reader.readLine()) != null) {
      if (line.isEmpty()) {
        continue;
      }
      String[] jobArgs = line.split("\t", -1);
      try {
        resetStaticState();
        runOne(jobArgs);
        protoOut.print("OK\n");
        protoOut.flush();
      } catch (Exception | AssertionError ex) {
        ex.printStackTrace(System.err);
        System.err.flush();
        String msg = ex.getClass().getName() + ": " + String.valueOf(ex.getMessage());
        msg = msg.replace('\r', ' ').replace('\n', ' ').replace('\t', ' ');
        protoOut.print("ERR\t" + msg + "\n");
        protoOut.flush();
      }
    }
  }

  private static void runOne(String[] args) throws Exception {
    int width = Integer.parseInt(args[2]), height = Integer.parseInt(args[3]);
    int quality = Integer.parseInt(args[4]);
    long seed = Long.parseLong(args[5]);
    Prefs prefs = Prefs.getPrefs();
    prefs.setTinaPreserveFreeCPUs(Integer.MAX_VALUE);
    prefs.setTinaRandomNumberGenerator(RandomGeneratorType.MARSAGLIA);
    prefs.setTinaRasterType(RasterCreator.FLOAT_INT_RASTER);
    if (prefs.getTinaRenderThreads() != 1) throw new AssertionError("expected one worker");
    boolean solidCorpus = args.length == 9 && args[8].equals("--solid");
    boolean solidNoDenoising = args.length == 9 && args[8].equals("--solid-no-denoising");
    boolean solid = solidCorpus || solidNoDenoising;
    boolean corpus = solidCorpus || (args.length == 9 && args[8].equals("--corpus"));
    boolean noDenoising = args.length == 9 && args[8].equals("--cpu-no-denoising");
    boolean simpleCapture = corpus || noDenoising || solidNoDenoising;
    if (corpus && Tools.getOSType() != Tools.OSType.LINUX) throw new IllegalStateException("expected Linux corpus host");
    String validatedSolidXml = null;
    if (solidNoDenoising) {
      if (width != 160 || height != 120 || quality != 20 || seed != 741103597L
          || !args[6].equals("0.25") || !args[7].equals("0.5")) {
        throw new IllegalArgumentException("solid-no-denoising requires 160 120 20 741103597 0.25 0.5");
      }
      validatedSolidXml = validateSolidNoDenoisingXml(new File(args[0]));
    }
    java.util.List<Flame> flames = validatedSolidXml != null
        ? new FlameReader(prefs).readFlamesfromXML(validatedSolidXml)
        : new FlameReader(prefs).readFlames(args[0]);
    if (simpleCapture && flames.size() != 1) throw new IllegalArgumentException("expected one scene");
    Flame flame = flames.get(0);
    if (solid && !flame.getSolidRenderSettings().isSolidRenderingEnabled()) {
      throw new IllegalArgumentException("expected enabled solid rendering");
    }
    if (corpus && flame.getAiPostDenoiser() != AIPostDenoiserType.NONE) throw new AssertionError("expected unavailable denoiser backends");
    if (simpleCapture && !flame.getBGImageFilename().isEmpty()) throw new IllegalArgumentException("external backdrop");
    if (noDenoising) {
      if (flame.getSolidRenderSettings().isSolidRenderingEnabled()) throw new IllegalArgumentException("expected ordinary rendering");
      flame.setAiPostDenoiser(AIPostDenoiserType.NONE);
    }
    if (solidNoDenoising) {
      flame.setAiPostDenoiser(AIPostDenoiserType.NONE);
    }
    flame.setSampleDensity(quality);
    flame.setPixelsPerUnitScale((width / (double) flame.getWidth() + height / (double) flame.getHeight()) / 2.0);
    // Leave legacy density estimation out of this first still-render contract.
    flame.setDeRadius(0.0);
    if (corpus || !args[6].equals("document") || !args[7].equals("document")) {
      flame.setAntialiasAmount(Double.parseDouble(args[6]));
      flame.setAntialiasRadius(Double.parseDouble(args[7]));
    }
    if (!simpleCapture && (flame.getSpatialOversampling() != Integer.parseInt(args[9]) || flame.getSpatialFilterRadius() != Double.parseDouble(args[10]) || flame.getLayers().size() != Integer.parseInt(args[8]))) {
      throw new AssertionError("unexpected layer count or oversampling");
    }
    if (!simpleCapture && !flame.getSpatialFilterKernel().name().equals(args[11])) {
      throw new AssertionError("unexpected filter kernel: " + flame.getSpatialFilterKernel());
    }
    // Renderer context and its only worker both obtain the cached MARSAGLIA#0 instance.
    RandomGeneratorFactory.getInstance(prefs, RandomGeneratorType.MARSAGLIA, 0).randomize(seed);
    boolean withAlpha = simpleCapture ? flame.isBGTransparency() : Boolean.parseBoolean(args[12]);
    if (withAlpha && !flame.isBGTransparency()) throw new AssertionError("expected transparent flame");
    RenderInfo info = new RenderInfo(width, height, RenderMode.PRODUCTION);
    info.setStoreRaster(true);
    RenderedFlame result = new FlameRenderer(flame, prefs, withAlpha, false).renderFlame(info);
    AbstractRaster raster = result.getRaster();
    if (solid) {
      writeSolidRaster(args[1], raster, flame.getSolidRenderSettings().getLights().size());
    } else {
      writeDensityRaster(args[1], raster);
    }

    File png = new File(args[1] + ".png");
    if (! ImageIO.write(result.getImage().getBufferedImg(), "png", png)) {
      throw new AssertionError("no PNG writer");
    }
    BufferedImage image = ImageIO.read(png);
    if (image == null || image.getWidth() != width || image.getHeight() != height) {
      throw new AssertionError("invalid decoded PNG dimensions");
    }
    try (DataOutputStream out = output(args[1], withAlpha ? ".rgba" : ".rgb")) {
      for (int y = 0; y < height; y++) {
        for (int x = 0; x < width; x++) {
          int rgb = image.getRGB(x, y);
          out.writeByte(rgb >>> 16);
          out.writeByte(rgb >>> 8);
          out.writeByte(rgb);
          if (withAlpha) out.writeByte(rgb >>> 24);
        }
      }
    }
  }

  private static void writeDensityRaster(String prefix, AbstractRaster raster) throws Exception {
    if (raster == null || raster.getClass() != RasterFloatInt.class) {
      throw new AssertionError("expected retained float/int raster");
    }
    RasterPoint bin = new RasterPoint(0);
    try (DataOutputStream out = output(prefix, ".raster")) {
      out.writeInt(raster.getRasterWidth());
      out.writeInt(raster.getRasterHeight());
      for (int y = 0; y < raster.getRasterHeight(); y++) {
        for (int x = 0; x < raster.getRasterWidth(); x++) {
          raster.readRasterPoint(x, y, bin);
          out.writeInt(Math.toIntExact(bin.count));
          out.writeFloat((float) bin.red);
          out.writeFloat((float) bin.green);
          out.writeFloat((float) bin.blue);
        }
      }
    }
  }

  private static void writeSolidRaster(String prefix, AbstractRaster raster, int lights) throws Exception {
    if (raster == null || raster.getClass() != RasterFloatIntForSolidRendering.class) {
      throw new AssertionError("expected retained native solid raster");
    }
    RasterPoint bin = new RasterPoint(lights);
    try (DataOutputStream out = output(prefix, ".solid")) {
      out.writeInt(raster.getRasterWidth());
      out.writeInt(raster.getRasterHeight());
      out.writeInt(lights);
      for (int y = 0; y < raster.getRasterHeight(); y++) {
        for (int x = 0; x < raster.getRasterWidth(); x++) {
          raster.readRasterPoint(x, y, bin);
          out.writeBoolean(bin.hasSolidColors);
          out.writeBoolean(bin.hasNormals);
          out.writeBoolean(bin.hasSSAO);
          out.writeBoolean(bin.hasMaterial);
          out.writeBoolean(bin.hasShadows);
          out.writeDouble(bin.solidRed);
          out.writeDouble(bin.solidGreen);
          out.writeDouble(bin.solidBlue);
          out.writeDouble(bin.nx);
          out.writeDouble(bin.ny);
          out.writeDouble(bin.nz);
          out.writeDouble(bin.zBuf);
          out.writeDouble(bin.ao);
          out.writeDouble(bin.material);
          out.writeDouble(bin.dofDist);
          for (int light = 0; light < lights; light++) {
            out.writeDouble(bin.hasShadows ? bin.visibility[light] : 0.0);
          }
        }
      }
    }
  }

  private static String validateSolidNoDenoisingXml(File input) throws Exception {
    byte[] bytes = java.nio.file.Files.readAllBytes(input.toPath());
    String raw = new String(bytes, java.nio.charset.StandardCharsets.UTF_8);
    int first = raw.indexOf("<flame");
    if (raw.contains("<!--") || first < 0 || first != raw.lastIndexOf("<flame")) {
      throw new IllegalArgumentException("expected single uncommented flame element");
    }
    int tagEnd = raw.indexOf('>', first);
    if (tagEnd < 0) {
      throw new IllegalArgumentException("unterminated flame element");
    }
    String openTag = raw.substring(first, tagEnd + 1);
    DocumentBuilderFactory factory = DocumentBuilderFactory.newInstance();
    factory.setFeature("http://apache.org/xml/features/disallow-doctype-decl", true);
    factory.setExpandEntityReferences(false);
    Element root = factory.newDocumentBuilder()
        .parse(new java.io.ByteArrayInputStream(bytes))
        .getDocumentElement();
    if (!"flame".equals(root.getTagName()) || !"1".equals(root.getAttribute("sld_render_enabled"))) {
      throw new IllegalArgumentException("expected enabled solid rendering");
    }
    String shadowType = root.hasAttribute("sld_render_shadow_type")
        ? root.getAttribute("sld_render_shadow_type") : "OFF";
    if (root.hasAttribute("sld_render_shadow_type")) {
      if (!openTag.contains("sld_render_shadow_type=\"" + shadowType + "\"")) {
        throw new IllegalArgumentException("non-canonical sld_render_shadow_type");
      }
      if (!"FAST".equals(shadowType) && !"OFF".equals(shadowType) && !"SMOOTH".equals(shadowType)) {
        throw new IllegalArgumentException("unsupported solid shadow type: " + shadowType);
      }
    }
    if (root.hasAttribute("sld_render_shadow_smooth_radius")) {
      String rawRadius = root.getAttribute("sld_render_shadow_smooth_radius");
      if (!openTag.contains("sld_render_shadow_smooth_radius=\"" + rawRadius + "\"")) {
        throw new IllegalArgumentException("non-canonical sld_render_shadow_smooth_radius");
      }
      double parsed;
      try {
        parsed = Double.parseDouble(rawRadius);
      } catch (NumberFormatException ex) {
        throw new IllegalArgumentException("invalid sld_render_shadow_smooth_radius");
      }
      if (!Double.isFinite(parsed) || ("SMOOTH".equals(shadowType) && parsed < 0.0)) {
        throw new IllegalArgumentException("unsupported sld_render_shadow_smooth_radius: " + rawRadius);
      }
    }
    if (root.hasAttribute("ai_post_denoiser")) {
      String denoiser = root.getAttribute("ai_post_denoiser");
      if (!"NONE".equals(denoiser) && !"OPTIX".equals(denoiser)) {
        throw new IllegalArgumentException("unsupported ai_post_denoiser: " + denoiser);
      }
    }
    if (root.hasAttribute("background_image") && !root.getAttribute("background_image").isEmpty()) {
      throw new IllegalArgumentException("external backdrop");
    }
    return raw;
  }

  private static DataOutputStream output(String prefix, String suffix) throws Exception {
    return new DataOutputStream(new BufferedOutputStream(new FileOutputStream(prefix + suffix)));
  }
}
