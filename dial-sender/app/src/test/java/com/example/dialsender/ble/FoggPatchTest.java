package com.example.dialsender.ble;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertThrows;
import static org.junit.Assume.assumeTrue;

import org.junit.Test;

import java.io.File;
import java.nio.file.Files;

/**
 * The published patches applied in Java give byte-for-byte the firmware the Rust tool rebuilds and the
 * emulator boots (the SHA-256 recorded in each patch). Needs the OEM firmware, which the repository does
 * not carry (Bring Your Own Firmware): skipped when it is not next to the sources.
 */
public class FoggPatchTest {
    private static final File OEM = new File("../../firmware/1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw");
    private static final File PATCHES = new File("src/main/assets/patches/thunder_v006");

    @Test
    public void publishedPatchesRebuildTheTestedFirmware() throws Exception {
        assumeTrue("OEM firmware not present", OEM.isFile());
        byte[] oem = Files.readAllBytes(OEM.toPath());
        File[] files = PATCHES.listFiles((d, n) -> n.endsWith(".fpatch"));
        assumeTrue(files != null && files.length > 0);
        for (File f : files) {
            FoggPatch p = FoggPatch.parse(Files.readAllBytes(f.toPath()));
            byte[] out = p.apply(oem);
            assertArrayEquals(p.resultSha256, FoggPatch.sha256(out));
            assertEquals(oem.length, out.length);
            assertEquals("the result is a valid .ufw for the Thunder", UfwFile.OK, UfwFile.check(out).problem);
        }
    }

    @Test
    public void refusesAnotherOriginal() throws Exception {
        File[] files = PATCHES.listFiles((d, n) -> n.endsWith(".fpatch"));
        assumeTrue(files != null && files.length > 0);
        FoggPatch p = FoggPatch.parse(Files.readAllBytes(files[0].toPath()));
        assertThrows(IllegalArgumentException.class, () -> p.apply(new byte[4096]));
        assertThrows(IllegalArgumentException.class, () -> FoggPatch.parse(new byte[8]));
    }
}
