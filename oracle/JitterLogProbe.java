// SPDX-License-Identifier: GPL-3.0-or-later
import java.io.BufferedOutputStream;
import java.io.DataOutputStream;
import java.util.Random;
import org.jwildfire.base.mathlib.MathLib;

public final class JitterLogProbe {
  private static void write(DataOutputStream out, double x) throws Exception {
    out.writeDouble(x);
    out.writeDouble(MathLib.log(x));
  }

  public static void main(String[] args) throws Exception {
    DataOutputStream out = new DataOutputStream(new BufferedOutputStream(System.out));
    for (double x : new double[] {0.0, -0.0, Double.MIN_VALUE, Double.MIN_NORMAL,
                                  Math.nextDown(1.0), 1.0, Math.nextUp(1.0), Double.MAX_VALUE,
                                  Double.POSITIVE_INFINITY, -1.0, Double.NaN}) {
      write(out, x);
    }
    Random random = new Random(742513L);
    for (int i = 0; i < 65536; i++) {
      write(out, random.nextInt(Integer.MAX_VALUE) * (1.0 / Integer.MAX_VALUE));
    }
    out.flush();
  }
}
