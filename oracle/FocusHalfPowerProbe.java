// SPDX-License-Identifier: GPL-3.0-or-later
import java.io.BufferedOutputStream;
import java.io.DataOutputStream;
import java.io.FileOutputStream;
import java.util.Random;

public final class FocusHalfPowerProbe {
  private static double power(double value, double exponent) {
    return Math.pow(value, exponent);
  }

  public static void main(String[] args) throws Exception {
    Random rng = new Random(1920);
    try (DataOutputStream out = new DataOutputStream(new BufferedOutputStream(new FileOutputStream(args[0])))) {
      for (double value : new double[] {0.0, -0.0, Double.MIN_VALUE, Double.MIN_NORMAL, 1.0, Double.MAX_VALUE}) {
        out.writeDouble(value);
        out.writeDouble(power(value, 0.5));
      }
      for (int i = 0; i < 65536; i++) {
        double value = Math.scalb(1.0 + rng.nextDouble(), i % 48 - 24);
        out.writeDouble(value);
        out.writeDouble(power(value, 0.5));
      }
    }
  }
}
