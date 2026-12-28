// SPDX-License-Identifier: GPL-3.0-or-later
// Generates and verifies crates/cpu/src/obj_mesh_primitives.bin from pinned
// JWildfire 9.20 OBJMeshPrimitiveWFFunc resources (all 25 non-mandelbulb
// primitives: indices 0..=23 and 25; index 24 mandelbulb is intentionally
// omitted with 0 vertices and 0 faces).
import com.owens.oobjloader.builder.Build;
import com.owens.oobjloader.builder.FaceVertex;
import com.owens.oobjloader.parser.Parse;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.InputStream;
import java.lang.reflect.Field;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.Arrays;
import java.util.List;
import org.jwildfire.create.tina.variation.mesh.Face;
import org.jwildfire.create.tina.variation.mesh.OBJMeshPrimitiveWFFunc;
import org.jwildfire.create.tina.variation.mesh.OBJMeshUtil;
import org.jwildfire.create.tina.variation.mesh.SimpleMesh;
import org.jwildfire.create.tina.variation.mesh.Vertex;

public class ObjMeshPrimitiveTable {
  private static final String[] PRIMITIVES = {
    "ball",
    "capsule",
    "cone",
    "diamond",
    "torus",
    "box",
    "gear15",
    "icosahedron",
    "tetrahedron",
    "octahedron",
    "dodecahedron",
    "wedge",
    "icosidodecahedron",
    "cubeoctahedron",
    "gears6a",
    "gears6s",
    "gears8a",
    "gears8s",
    "gears12a",
    "gears12s",
    "gears16a",
    "gears16s",
    "gears24a",
    "gears24s",
    null, // 24: mandelbulb (omitted)
    "drop"
  };

  private static SimpleMesh loadRawMesh(String name) throws Exception {
    InputStream is = OBJMeshPrimitiveWFFunc.class.getResourceAsStream(name + ".obj");
    if (is == null) {
      throw new IllegalStateException("missing resource: " + name + ".obj");
    }
    File tmp = OBJMeshUtil.obj2file(is);
    try {
      Build builder = new Build();
      new Parse(builder, tmp.getAbsolutePath());
      SimpleMesh mesh = new SimpleMesh();
      for (com.owens.oobjloader.builder.Face face : builder.faces) {
        List<FaceVertex> vertices = face.vertices;
        if (vertices.size() == 3) {
          FaceVertex f1 = vertices.get(0);
          FaceVertex f2 = vertices.get(1);
          FaceVertex f3 = vertices.get(2);
          int v0 = mesh.addVertex(f1.v.x, f1.v.y, f1.v.z);
          int v1 = mesh.addVertex(f2.v.x, f2.v.y, f2.v.z);
          int v2 = mesh.addVertex(f3.v.x, f3.v.y, f3.v.z);
          mesh.addFace(v0, v1, v2);
        } else if (vertices.size() == 4) {
          FaceVertex f1 = vertices.get(0);
          FaceVertex f2 = vertices.get(1);
          FaceVertex f3 = vertices.get(2);
          FaceVertex f4 = vertices.get(3);
          int v0 = mesh.addVertex(f1.v.x, f1.v.y, f1.v.z);
          int v1 = mesh.addVertex(f2.v.x, f2.v.y, f2.v.z);
          int v2 = mesh.addVertex(f3.v.x, f3.v.y, f3.v.z);
          int v3 = mesh.addVertex(f4.v.x, f4.v.y, f4.v.z);
          mesh.addFace(v0, v1, v2);
          mesh.addFace(v0, v2, v3);
        }
      }
      return mesh;
    } finally {
      tmp.delete();
    }
  }

  private static byte[] buildTable() throws Exception {
    Field verticesField = SimpleMesh.class.getDeclaredField("vertices");
    verticesField.setAccessible(true);

    int count = PRIMITIVES.length;
    int headerSize = 8 + count * 12;
    ByteArrayOutputStream payload = new ByteArrayOutputStream();
    int[] vCounts = new int[count];
    int[] fCounts = new int[count];
    int[] offsets = new int[count];

    for (int i = 0; i < count; i++) {
      String name = PRIMITIVES[i];
      if (name == null) {
        continue;
      }
      SimpleMesh mesh = loadRawMesh(name);
      @SuppressWarnings("unchecked")
      List<Vertex> verts = (List<Vertex>) verticesField.get(mesh);
      List<Face> faces = mesh.getFaces();
      if (verts.size() > 65535) {
        throw new IllegalStateException(name + " exceeds u16 vertex limit: " + verts.size());
      }
      vCounts[i] = verts.size();
      fCounts[i] = faces.size();
      offsets[i] = headerSize + payload.size();

      ByteBuffer buf = ByteBuffer.allocate(verts.size() * 12 + faces.size() * 6);
      buf.order(ByteOrder.LITTLE_ENDIAN);
      for (Vertex v : verts) {
        buf.putInt(Float.floatToRawIntBits(v.x));
        buf.putInt(Float.floatToRawIntBits(v.y));
        buf.putInt(Float.floatToRawIntBits(v.z));
      }
      for (Face f : faces) {
        buf.putShort((short) f.v1);
        buf.putShort((short) f.v2);
        buf.putShort((short) f.v3);
      }
      payload.write(buf.array());
    }

    ByteBuffer header = ByteBuffer.allocate(headerSize);
    header.order(ByteOrder.LITTLE_ENDIAN);
    header.put((byte) 'O');
    header.put((byte) 'B');
    header.put((byte) 'J');
    header.put((byte) 'M');
    header.putInt(count);
    for (int i = 0; i < count; i++) {
      header.putInt(vCounts[i]);
      header.putInt(fCounts[i]);
      header.putInt(offsets[i]);
    }

    ByteArrayOutputStream full = new ByteArrayOutputStream(headerSize + payload.size());
    full.write(header.array());
    full.write(payload.toByteArray());
    return full.toByteArray();
  }

  public static void main(String[] args) throws Exception {
    if (args.length == 2 && "--verify".equals(args[0])) {
      Path target = Paths.get(args[1]);
      byte[] expected = buildTable();
      byte[] actual = Files.readAllBytes(target);
      if (!Arrays.equals(expected, actual)) {
        throw new IllegalStateException(
            "obj_mesh_primitives.bin mismatch: expected "
                + expected.length
                + " bytes, actual "
                + actual.length
                + " bytes");
      }
      System.out.println("Verified " + target + " (" + actual.length + " bytes, 25 primitives)");
    } else if (args.length == 1) {
      Path target = Paths.get(args[0]);
      byte[] bytes = buildTable();
      Files.write(target, bytes);
      System.out.println("Wrote " + target + " (" + bytes.length + " bytes, 25 primitives)");
    } else {
      System.err.println("Usage: ObjMeshPrimitiveTable [--verify] <output.bin>");
      System.exit(2);
    }
  }
}
