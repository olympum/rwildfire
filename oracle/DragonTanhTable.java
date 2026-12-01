// SPDX-License-Identifier: GPL-3.0-or-later
import java.io.DataOutputStream;
import java.io.BufferedOutputStream;

// Run with the pinned JDK to regenerate dragon_tanh.bin.
public class DragonTanhTable {
  public static void main(String[] args) throws Exception {
    try (DataOutputStream out = new DataOutputStream(new BufferedOutputStream(System.out))) {
      for (int i = -1024; i < 1024; i++) {
        double t = i / 1024.0;
        out.writeDouble(StrictMath.exp(t));
        if (i <= 0) out.writeDouble(-StrictMath.expm1(-t));
      }
      for (int i = 0; i < 44; i++) {
        out.writeDouble(StrictMath.exp(i));
        out.writeDouble(StrictMath.exp(-i));
      }
    }
  }
}
