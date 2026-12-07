package com.example.dialsender.ble;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import android.util.Base64;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.Signature;
import java.security.spec.ECGenParameterSpec;
import java.util.List;

/** Fogg firmware versions: the carried index, the published (signed) one, and which patch wins. */
@RunWith(RobolectricTestRunner.class)
public class FoggPatchesTest {
    private static final File ASSETS = new File("src/main/assets/patches");
    private static final File VERSION = new File("../../firmware/patches/VERSION");

    private static String carriedJson() throws IOException {
        return new String(Files.readAllBytes(new File(ASSETS, "index.json").toPath()), StandardCharsets.UTF_8);
    }

    @Test
    public void the_carried_patches_are_this_fogg_version_with_notes() throws Exception {
        String version = new String(Files.readAllBytes(VERSION.toPath()), StandardCharsets.UTF_8).trim();
        List<FoggPatches.Entry> l = FoggPatches.parse(carriedJson());
        assertFalse(l.isEmpty());
        for (FoggPatches.Entry e : l) {
            assertEquals(e.id, version, e.foggVersion);
            assertTrue(e.id, e.variantCode > 0);
            assertFalse(e.id, e.notes.isEmpty());
            assertFalse(e.remote);
            byte[] d = Files.readAllBytes(new File(ASSETS, e.file).toPath());
            assertEquals(e.id, e.sha256, FoggPatch.hex(FoggPatch.sha256(d)));
        }
    }

    @Test
    public void versions_order_by_number_and_unnumbered_is_oldest() {
        assertTrue(FoggPatches.compareVersions("1.10.0", "1.9.9") > 0);
        assertTrue(FoggPatches.compareVersions("2.0.0", "10.0.0") < 0);
        assertEquals(0, FoggPatches.compareVersions("1.0.0", "1.0.0"));
        assertTrue(FoggPatches.compareVersions("0.0.1", "") > 0);
        assertTrue(FoggPatches.compareVersions("", "0.0.1") < 0);
        assertEquals(0, FoggPatches.compareVersions("", ""));
    }

    /** What publish.py makes of the carried index: format, serial, versioned file names. */
    private static byte[] published(int serial, String version) throws Exception {
        JSONObject in = new JSONObject(carriedJson());
        JSONArray out = new JSONArray();
        JSONArray a = in.getJSONArray("patches");
        for (int i = 0; i < a.length(); i++) {
            JSONObject p = a.getJSONObject(i);
            p.put("fogg_version", version);
            p.put("file", p.getString("id") + "-" + version + ".fpatch");
            out.put(p);
        }
        JSONObject o = new JSONObject().put("format", 1).put("serial", serial).put("patches", out);
        return o.toString().getBytes(StandardCharsets.UTF_8);
    }

    private static byte[] sign(KeyPair kp, byte[] d) throws Exception {
        Signature s = Signature.getInstance("SHA256withECDSA");
        s.initSign(kp.getPrivate());
        s.update(d);
        return s.sign();
    }

    @Test
    public void a_published_index_must_be_signed_and_not_older() throws Exception {
        KeyPairGenerator g = KeyPairGenerator.getInstance("EC");
        g.initialize(new ECGenParameterSpec("secp256r1"));
        KeyPair kp = g.generateKeyPair(), other = g.generateKeyPair();
        String pub = Base64.encodeToString(kp.getPublic().getEncoded(), Base64.NO_WRAP);
        byte[] json = published(5, "9.9.9");

        FoggPatches.Index idx = FoggPatches.verify(json, sign(kp, json), pub, 5);
        assertEquals(5, idx.serial);
        for (FoggPatches.Entry e : idx.patches) {
            assertTrue(e.remote);
            assertEquals("9.9.9", e.foggVersion);
        }
        refused(json, sign(other, json), pub, 0, "signature");
        refused(json, sign(kp, json), pub, 6, "older");
        byte[] evil = new String(json, StandardCharsets.UTF_8).replace("es-en-9.9.9.fpatch", "../es-en.fpatch")
                .getBytes(StandardCharsets.UTF_8);
        refused(evil, sign(kp, evil), pub, 0, "bad file name");
    }

    private static void refused(byte[] json, byte[] sig, String key, int min, String why) {
        try {
            FoggPatches.verify(json, sig, key, min);
            fail("accepted, expected: " + why);
        } catch (IOException e) {
            assertTrue(e.getMessage(), e.getMessage().contains(why));
        }
    }

    @Test
    public void the_newest_version_wins_and_a_tie_keeps_the_carried_copy() throws Exception {
        KeyPairGenerator g = KeyPairGenerator.getInstance("EC");
        g.initialize(new ECGenParameterSpec("secp256r1"));
        KeyPair kp = g.generateKeyPair();
        String pub = Base64.encodeToString(kp.getPublic().getEncoded(), Base64.NO_WRAP);
        List<FoggPatches.Entry> carried = FoggPatches.parse(carriedJson());
        String now = carried.get(0).foggVersion;

        byte[] newer = published(2, "99.0.0");
        List<FoggPatches.Entry> m = FoggPatches.merge(carried, FoggPatches.verify(newer, sign(kp, newer), pub, 0).patches);
        assertEquals(carried.size(), m.size());
        for (FoggPatches.Entry e : m) {
            assertTrue(e.remote);
            assertEquals("99.0.0", e.foggVersion);
        }
        byte[] same = published(3, now);
        for (FoggPatches.Entry e : FoggPatches.merge(carried, FoggPatches.verify(same, sign(kp, same), pub, 0).patches)) {
            assertFalse("same version: use the carried patch", e.remote);
        }
        byte[] older = published(4, "0.0.1");
        for (FoggPatches.Entry e : FoggPatches.merge(carried, FoggPatches.verify(older, sign(kp, older), pub, 0).patches)) {
            assertEquals(now, e.foggVersion);
        }
        assertEquals("es-en", FoggPatches.forVariant(m, 2).variant);
        assertEquals("intl", FoggPatches.forVariant(m, 1).variant);
        assertNull("hand-built: no update", FoggPatches.forVariant(m, 0));
    }
}
