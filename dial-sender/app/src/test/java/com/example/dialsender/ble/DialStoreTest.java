package com.example.dialsender.ble;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;

/**
 * The dial store index check (DialStore). The fixture in resources/dialstore/ was made by
 * dial-store/tools/store.py from a one-element test dial and signed with `openssl dgst -sha256 -sign`
 * (as the GitHub workflow does) with a throwaway test key, so Java is checked against what the publishing
 * side produces.
 */
@RunWith(RobolectricTestRunner.class)
public class DialStoreTest {

    private static byte[] res(String dir, String name) throws IOException {
        try (InputStream in = DialStoreTest.class.getClassLoader().getResourceAsStream(dir + "/" + name)) {
            assertNotNull(name, in);
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] b = new byte[8192];
            int n;
            while ((n = in.read(b)) > 0) out.write(b, 0, n);
            return out.toByteArray();
        }
    }

    private static byte[] res(String name) throws IOException {
        return res("dialstore", name);
    }

    private static String testKey() throws IOException {
        return new String(res("test_public.b64"), StandardCharsets.US_ASCII).trim();
    }

    @Test
    public void an_openssl_signed_index_verifies() throws Exception {
        DialStore.Index i = DialStore.verify(res("index.json"), res("index.json.sig"), testKey(), 0);
        assertEquals(1, i.serial);
        assertEquals(1, i.dials.size());
        DialStore.Dial d = i.byId("test-dial");
        assertEquals("Test Dial", d.name);
        assertEquals(3, d.version);
        assertEquals(466, d.screen);
        assertEquals("test-dial-3.bin", d.file);
        assertEquals("Una esfera de prueba.", d.about(true));
        assertEquals("A plain test dial.", d.about(false));
        assertEquals("Test Dial.bin", d.localName());
        byte[] bin = DialStore.checkDial(d, res("test-dial-3.bin"));
        assertEquals(d.size, bin.length);
        DialStore.checkPreview(d, res("test-dial-3.png"));
    }

    @Test
    public void tampering_is_refused() throws Exception {
        byte[] json = res("index.json"), sig = res("index.json.sig");
        String k = testKey();
        byte[] bad = json.clone();
        int at = new String(json, StandardCharsets.UTF_8).indexOf("\"version\": 3") + 11;
        bad[at] = '4';
        try {
            DialStore.verify(bad, sig, k, 0);
            fail("a changed index verified");
        } catch (IOException e) {
            assertTrue(e.getMessage(), e.getMessage().contains("signature"));
        }
        // An older index than one already accepted.
        try {
            DialStore.verify(json, sig, k, 2);
            fail("a replayed index verified");
        } catch (IOException e) {
            assertTrue(e.getMessage(), e.getMessage().contains("older"));
        }
        // The dial's bytes and the preview must be the indexed ones.
        DialStore.Dial d = DialStore.verify(json, sig, k, 0).byId("test-dial");
        byte[] bin = res("test-dial-3.bin");
        bin[bin.length - 1] ^= 1;
        try {
            DialStore.checkDial(d, bin);
            fail("a changed dial passed");
        } catch (IOException e) {
            assertTrue(e.getMessage(), e.getMessage().contains("SHA-256"));
        }
        try {
            DialStore.checkPreview(d, res("test-dial-3.bin"));
            fail("a wrong preview passed");
        } catch (IOException e) {
            assertTrue(e.getMessage(), e.getMessage().contains("SHA-256"));
        }
    }

    @Test
    public void an_app_index_is_not_a_dial_index() throws Exception {
        // resources/store/ is an app index signed by its own test key: valid signature, wrong kind.
        String appKey = new String(res("store", "test_public.b64"), StandardCharsets.US_ASCII).trim();
        try {
            DialStore.verify(res("store", "index.json"), res("store", "index.json.sig"), appKey, 0);
            fail("an app index was taken as a dial index");
        } catch (IOException e) {
            assertTrue(e.getMessage(), e.getMessage().contains("not a dial index"));
        }
    }

    @Test
    public void the_header_the_firmware_loads() throws Exception {
        assertNull(DialStore.headerProblem(res("test-dial-3.bin")));
        assertNotNull(DialStore.headerProblem(new byte[] {1, 0, 1}));
        // byte 3 is the format: above 2, dial_bin_load_header loads no element.
        byte[] b = res("test-dial-3.bin");
        b[3] = 3;
        assertNotNull(DialStore.headerProblem(b));
        b[3] = 2;
        b[2] = 25;                       // 25 elements: over the firmware's 24
        assertNotNull(DialStore.headerProblem(b));
        b[2] = 0;
        assertNotNull(DialStore.headerProblem(b));
        assertNotNull(DialStore.headerProblem(new byte[DialStore.SLOT + 1]));
    }

    @Test
    public void second_zone_types_are_dial_types() throws Exception {
        // The last element's type byte (low 7 bits): the Fogg second-time-zone types 0x30..0x36 pass
        // (Destination Time was refused with "element 7: type"; 0x35 / 0x36 are the zone's hands); the
        // gap 0x2B..0x2F and 0x37 do not.
        byte[] b = res("test-dial-3.bin");
        int t = 4 + ((b[2] & 0xFF) - 1) * 20 + 15;
        int alpha = b[t] & 0x80;
        for (int type : new int[] {0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36}) {
            b[t] = (byte) (alpha | type);
            assertNull(Integer.toHexString(type), DialStore.headerProblem(b));
        }
        for (int type : new int[] {0x2B, 0x2F, 0x37, 0x7F}) {
            b[t] = (byte) (alpha | type);
            assertNotNull(Integer.toHexString(type), DialStore.headerProblem(b));
        }
    }

    @Test
    public void the_animated_preview_is_optional_and_named_by_id_and_version() throws Exception {
        String h = "0".repeat(64);
        String base = "{\"id\":\"a-b\",\"name\":\"A\",\"version\":2,\"screen\":466,\"file\":\"a-b-2.bin\","
                + "\"size\":100,\"sha256\":\"" + h + "\",\"preview\":\"a-b-2.png\",\"preview_sha256\":\"" + h + "\"";
        assertNull(new DialStore.Dial(new org.json.JSONObject(base + "}")).previewAnim);
        DialStore.Dial d = new DialStore.Dial(new org.json.JSONObject(
                base + ",\"preview_anim\":\"a-b-2.webp\",\"preview_anim_sha256\":\"" + h + "\"}"));
        assertEquals("a-b-2.webp", d.previewAnim);
        assertNull(d.foggMin);
        assertEquals("1.1.0", new DialStore.Dial(new org.json.JSONObject(base + ",\"fogg\":\"1.1.0\"}")).foggMin);
        try {
            new DialStore.Dial(new org.json.JSONObject(base + ",\"fogg\":\"new\"}"));
            fail("a malformed Fogg version was accepted");
        } catch (IOException expected) {
        }
        try {
            new DialStore.Dial(new org.json.JSONObject(
                    base + ",\"preview_anim\":\"../x.webp\",\"preview_anim_sha256\":\"" + h + "\"}"));
            fail("a preview outside the dial's own name was accepted");
        } catch (IOException expected) {
        }
    }

    private static DialStore.Dial dial(String extra) throws Exception {
        String h = "0".repeat(64);
        return new DialStore.Dial(new org.json.JSONObject("{\"id\":\"a-b\",\"name\":\"A\",\"version\":1,"
                + "\"screen\":466,\"file\":\"a-b-1.bin\",\"size\":100,\"sha256\":\"" + h + "\","
                + "\"preview\":\"a-b-1.png\",\"preview_sha256\":\"" + h + "\"" + extra + "}"));
    }

    @Test
    public void the_store_lists_a_dial_only_for_a_firmware_that_draws_it() throws Exception {
        DialStore.Dial plain = dial(""), next = dial(",\"fogg\":\"1.3.0\"");
        // Without foggMin: every watch, stock included.
        assertTrue(DialStore.draws(plain, null, false));
        // With foggMin: not on stock firmware (or a watch never seen), not on an older Fogg ...
        assertFalse(DialStore.draws(next, null, false));
        assertFalse(DialStore.draws(next, "1.2.0", false));
        // ... but on that version and later ones (compared as numbers, not text).
        assertTrue(DialStore.draws(next, "1.3.0", false));
        assertTrue(DialStore.draws(next, "1.10.0", false));
        // A hand-built Fogg firmware does not say which mods it has.
        assertTrue(DialStore.draws(next, null, true));
    }

    @Test
    public void features_are_optional_and_unknown_ones_are_kept() throws Exception {
        assertTrue(dial("").features.isEmpty());
        DialStore.Dial d = dial(",\"features\":[\"dual\",\"later\"]");
        assertTrue(d.has("dual"));
        assertFalse(dial("").has("dual"));
        assertEquals(2, d.features.size());
    }

    @Test
    public void variants_of_a_family_share_one_tile_in_order() throws Exception {
        String h = "0".repeat(64);
        java.util.function.BiFunction<String, String, DialStore.Dial> mk = (id, extra) -> {
            try {
                return new DialStore.Dial(new org.json.JSONObject("{\"id\":\"" + id + "\",\"name\":\"" + id
                        + "\",\"version\":1,\"screen\":466,\"file\":\"" + id + "-1.bin\",\"size\":100,"
                        + "\"sha256\":\"" + h + "\",\"preview\":\"" + id + "-1.png\",\"preview_sha256\":\""
                        + h + "\"" + extra + "}"));
            } catch (Exception e) {
                throw new RuntimeException(e);
            }
        };
        DialStore.Dial a = mk.apply("a", ""),
                one = mk.apply("t", ",\"family\":\"t\",\"variant\":\"1 zone\",\"variant_es\":\"1 zona\""),
                b = mk.apply("b", ""),
                two = mk.apply("t-dual", ",\"family\":\"t\",\"variant\":\"2 zones\",\"variant_es\":\"2 zonas\""),
                noLabel = mk.apply("c", ",\"family\":\"t\"");
        java.util.List<java.util.List<DialStore.Dial>> t =
                DialStore.tiles(java.util.Arrays.asList(a, one, b, two, noLabel));
        assertEquals(4, t.size());
        assertEquals(java.util.Arrays.asList(one, two), t.get(1));   // where the first variant is
        assertEquals(java.util.Collections.singletonList(noLabel), t.get(3));   // no label: on its own
        assertEquals("2 zonas", two.variant(true));
        assertEquals("2 zones", two.variant(false));
        assertNull(a.variant(true));
        // A family whose other variant the watch cannot draw leaves a tile of one.
        assertEquals(1, DialStore.tiles(java.util.Collections.singletonList(two)).get(0).size());
    }
}
