// SPDX-License-Identifier: GPL-3.0-or-later
import java.io.BufferedOutputStream;
import java.io.DataOutputStream;
import java.util.Random;
import org.jwildfire.create.tina.base.weightingfield.CubicFractalNoiseWeightingField;

public final class CubicNoiseProbe {
  public static void main(String[] args) throws Exception {
    Random rng = new Random(741103597L);
    try (DataOutputStream out = new DataOutputStream(new BufferedOutputStream(System.out))) {
      for (int config = 0; config < 2; config++) {
        CubicFractalNoiseWeightingField field = new CubicFractalNoiseWeightingField();
        if (config == 1) {
          field.setSeed(1289);
          field.setFrequency(1.7304);
          field.setGain(0.012);
          field.setLacunarity(0.524);
          field.setOctaves(3);
        }
        for (int i = 0; i < 8192; i++) {
          double x = i < 9 ? i - 4.0 : rng.nextDouble() * 32.0 - 16.0;
          double y = i < 9 ? 0.0 : rng.nextDouble() * 32.0 - 16.0;
          double z = i < 9 ? 0.0 : rng.nextDouble() * 32.0 - 16.0;
          out.writeDouble(x);
          out.writeDouble(y);
          out.writeDouble(z);
          out.writeDouble(field.getValue(x, y, z));
        }
      }
    }
  }
}
