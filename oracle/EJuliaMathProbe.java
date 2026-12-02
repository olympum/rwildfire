// SPDX-License-Identifier: GPL-3.0-or-later
import java.io.BufferedOutputStream;
import java.io.DataOutputStream;
import java.util.Random;
import org.jwildfire.base.mathlib.BaseMathLibType;
import org.jwildfire.base.mathlib.MathLib;

public class EJuliaMathProbe {
  private static void row(DataOutputStream out, double angle, double hyper) throws Exception {
    out.writeDouble(angle);
    out.writeDouble(hyper);
    out.writeDouble(MathLib.acos(angle));
    out.writeDouble(MathLib.sinh(hyper));
    out.writeDouble(MathLib.cosh(hyper));
  }

  public static void main(String[] args) throws Exception {
    MathLib.setBaseMathLibType(BaseMathLibType.FAST_MATH);
    try (DataOutputStream out = new DataOutputStream(new BufferedOutputStream(System.out))) {
      Random rng = new Random(741103597L);
      for (int i = 0; i < 65536; i++) {
        double angle = 2.0 * rng.nextDouble() - 1.0;
        double limit = i % 2 == 0 ? 1.0 : 25.0;
        row(out, angle, limit * (2.0 * rng.nextDouble() - 1.0));
      }
      for (int i = 1; i <= 53; i++) {
        double nearOne = 1.0 - Math.scalb(1.0, -i);
        row(out, nearOne, Math.scalb(1.0, -i));
        row(out, -nearOne, -Math.scalb(1.0, -i));
      }
      double[] edges = {0.0, -0.0, Math.scalb(1.0, -28), Math.scalb(1.0, -27),
          0.9563047559630354, 1.0, 18.714973875118524, 22.0, 709.782712893384,
          Double.POSITIVE_INFINITY};
      for (double edge : edges) {
        for (double x : new double[] {Math.nextDown(edge), edge, Math.nextUp(edge)}) {
          row(out, x, x);
          row(out, -x, -x);
        }
      }
      row(out, Double.NaN, Double.NaN);
    }
  }
}
