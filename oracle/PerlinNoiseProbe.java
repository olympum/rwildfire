// SPDX-License-Identifier: GPL-3.0-or-later
import java.io.BufferedOutputStream;
import java.io.DataOutputStream;
import java.util.Random;
import org.jwildfire.create.tina.base.weightingfield.PerlinNoiseWeightingField;

public final class PerlinNoiseProbe {
  private static final double[][] EDGES = {
    {123456.75, -654321.5, 98765.25},
    {-123456.75, 654321.5, -98765.25},
    {10000000.0, -10000000.0, 10000000.0},
    {-10000000.0, 10000000.0, -10000000.0},
    {16777216.0, -16777216.0, 8388608.0},
    {-16777216.0, 16777216.0, -8388608.0},
    {0.0, -0.0, 1.0},
    {-1.0, 1.0, -0.0},
    {0.49999997, -0.50000006, 1.4999999},
    {-0.50000006, 0.49999997, -1.4999999},
    {1.0, 1.0, 1.0},
    {-1.0, -1.0, -1.0},
    {2.0, -3.0, 4.0},
    {-2.0, 3.0, -4.0},
  };

  public static void main(String[] args) throws Exception {
    Random rng = new Random(741103597L);
    try (DataOutputStream out = new DataOutputStream(new BufferedOutputStream(System.out))) {
      for (int config = 0; config < 2; config++) {
        PerlinNoiseWeightingField field = new PerlinNoiseWeightingField();
        if (config == 1) {
          field.setSeed(1289);
          field.setFrequency(2.317);
        }
        for (int i = 0; i < 8192; i++) {
          double x;
          double y;
          double z;
          if (i < 17) {
            double v = (i - 8) * 0.5;
            x = v;
            y = -v;
            z = (i - 8) * 0.25;
          } else if (i < 17 + EDGES.length) {
            double[] p = EDGES[i - 17];
            x = p[0];
            y = p[1];
            z = p[2];
          } else {
            x = rng.nextDouble() * 32.0 - 16.0;
            y = rng.nextDouble() * 32.0 - 16.0;
            z = rng.nextDouble() * 32.0 - 16.0;
          }
          out.writeDouble(x);
          out.writeDouble(y);
          out.writeDouble(z);
          out.writeDouble(field.getValue(x, y, z));
        }
      }
    }
  }
}
