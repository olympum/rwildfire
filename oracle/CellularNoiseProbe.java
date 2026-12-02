// SPDX-License-Identifier: GPL-3.0-or-later
import java.io.BufferedOutputStream;
import java.io.DataOutputStream;
import java.util.Random;
import org.jwildfire.create.tina.base.weightingfield.*;

public final class CellularNoiseProbe {
  public static void main(String[] args) throws Exception {
    Random rng = new Random(741103597L);
    try (DataOutputStream out = new DataOutputStream(new BufferedOutputStream(System.out))) {
      for (int config = 0; config < 2; config++) {
        CellularNoiseWeightingField field = new CellularNoiseWeightingField();
        field.setReturnType(CellularNoiseReturnType.DISTANCE2);
        field.setDistanceFunction(config == 0 ? CellularNoiseDistanceFunction.EUCLIDIAN : CellularNoiseDistanceFunction.MANHATTAN);
        field.setSeed(config == 0 ? 1337 : 1331);
        field.setFrequency(config == 0 ? 1.0 : 11.6184);
        for (int i = 0; i < 8192; i++) {
          double x = i < 17 ? (i - 8) * 0.5 : rng.nextDouble() * 32.0 - 16.0;
          double y = i < 17 ? 0.0 : rng.nextDouble() * 32.0 - 16.0;
          double z = i < 17 ? 0.0 : rng.nextDouble() * 32.0 - 16.0;
          out.writeDouble(x);
          out.writeDouble(y);
          out.writeDouble(z);
          out.writeDouble(field.getValue(x, y, z));
        }
      }
    }
  }
}
