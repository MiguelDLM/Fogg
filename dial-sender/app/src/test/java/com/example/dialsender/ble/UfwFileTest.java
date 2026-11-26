package com.example.dialsender.ble;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;
import static org.junit.Assume.assumeTrue;

import org.junit.Test;

import java.io.File;
import java.nio.file.Files;

/**
 * Against the original V006 file when it is in the working copy (it is not in the repository:
 * vendor code). Then against copies of it, each damaged where the watch would notice.
 */
public class UfwFileTest {

    private static byte[] original() throws Exception {
        File dir = new File(System.getProperty("user.dir"), "../../firmware");
        File[] f = dir.listFiles((d, n) -> n.endsWith(".ufw") && n.contains("Thunder_V006"));
        assumeTrue("no .ufw in firmware/", f != null && f.length > 0);
        return Files.readAllBytes(f[0].toPath());
    }

    @Test
    public void theOriginalPasses() throws Exception {
        UfwFile u = UfwFile.check(original());
        assertTrue("problem " + u.problem + " " + u.detail, u.ok());
        assertEquals(1612596, u.appLength);
    }

    @Test
    public void aChangedByteIsCaught() throws Exception {
        byte[] raw = original();
        byte[] a = raw.clone();
        a[0x3000] ^= 1; // inside flash.bin
        assertEquals(UfwFile.BAD_MEMBER, UfwFile.check(a).problem);
        byte[] b = raw.clone();
        b[10] ^= 1; // the header
        assertEquals(UfwFile.BAD_HEADER, UfwFile.check(b).problem);
        byte[] c = java.util.Arrays.copyOf(raw, raw.length - 1);
        assertTrue(!UfwFile.check(c).ok());
    }

    /** The Kronos 2's firmware: same chip and key, everything else valid; another watch. */
    @Test
    public void anotherModelIsRefused() throws Exception {
        File dir = new File(System.getProperty("user.dir"), "../../firmware/siblings");
        File[] f = dir.listFiles((d, n) -> n.endsWith(".ufw") && n.contains("KRONOS_2"));
        assumeTrue(f != null && f.length > 0);
        byte[] raw = Files.readAllBytes(f[0].toPath());
        assertEquals(UfwFile.OK, UfwFile.check(raw, null).problem);
        assertEquals(UfwFile.NOT_THIS_WATCH, UfwFile.check(raw).problem);
        assertEquals(UfwFile.OK, UfwFile.check(raw, "AM18_KRONOS_2").problem);
    }

    @Test
    public void nothingIsNotAFirmware() {
        assertEquals(UfwFile.TOO_SHORT, UfwFile.check(new byte[10]).problem);
        assertEquals(UfwFile.BAD_HEADER, UfwFile.check(new byte[4096]).problem);
    }
}
