package com.example.dialsender.ble;

import static org.junit.Assert.assertEquals;
import static org.junit.Assume.assumeTrue;

import org.junit.Test;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.util.Random;

/** Files shared to Fogg are recognised by their bytes (FoggFile), whatever their name. */
public class FoggFileTest {

    private static byte[] res(String path) throws IOException {
        try (InputStream in = FoggFileTest.class.getClassLoader().getResourceAsStream(path)) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] b = new byte[8192];
            int n;
            while ((n = in.read(b)) > 0) out.write(b, 0, n);
            return out.toByteArray();
        }
    }

    private static File[] local(String dir, String suffix, String contains) {
        File d = new File(System.getProperty("user.dir"), dir);
        File[] f = d.listFiles((x, n) -> n.endsWith(suffix) && n.contains(contains));
        return f == null ? new File[0] : f;
    }

    @Test
    public void an_app_package() throws Exception {
        assertEquals(FoggFile.Kind.APP, FoggFile.detect(res("store/notas-1.fapp")));
    }

    @Test
    public void a_dial() throws Exception {
        assertEquals(FoggFile.Kind.DIAL, FoggFile.detect(res("dialstore/test-dial-3.bin")));
    }

    @Test
    public void other_bytes_are_nothing_of_ours() throws Exception {
        assertEquals(FoggFile.Kind.UNKNOWN, FoggFile.detect(null));
        assertEquals(FoggFile.Kind.UNKNOWN, FoggFile.detect(new byte[3]));
        assertEquals(FoggFile.Kind.UNKNOWN, FoggFile.detect(res("dialstore/test-dial-3.png")));
        byte[] noise = new byte[200_000];
        new Random(7).nextBytes(noise);
        assertEquals(FoggFile.Kind.UNKNOWN, FoggFile.detect(noise));
        // A dial with one descriptor broken (frame count 0) is not taken for a dial.
        byte[] d = res("dialstore/test-dial-3.bin");
        d[4 + 14] = 0;
        assertEquals(FoggFile.Kind.UNKNOWN, FoggFile.detect(d));
    }

    @Test
    public void the_stock_firmware_and_a_vendor_dial() throws Exception {
        // Local files only (never in the repository): skipped without them.
        File[] ufw = local("../../firmware", ".ufw", "Thunder_V006");
        File[] dial = local("../../firmware", ".bin", "Kronos Thunder");
        assumeTrue("no stock .ufw / vendor dial in firmware/", ufw.length > 0 && dial.length > 0);
        assertEquals(FoggFile.Kind.FIRMWARE, FoggFile.detect(Files.readAllBytes(ufw[0].toPath())));
        assertEquals(FoggFile.Kind.DIAL, FoggFile.detect(Files.readAllBytes(dial[0].toPath())));
    }
}
