package com.example.dialsender.ble;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import android.util.Base64;

import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.Signature;
import java.security.spec.ECGenParameterSpec;

/**
 * The store index check (FoggStore). The fixture in resources/store/ was made by
 * firmware/apps/sdk/store.py and signed with `openssl dgst -sha256 -sign` (as the GitHub workflow does)
 * with a throwaway test key, so this also checks that Java accepts what the publishing side produces.
 */
@RunWith(RobolectricTestRunner.class)
public class FoggStoreTest {

    private static byte[] res(String name) throws IOException {
        try (InputStream in = FoggStoreTest.class.getClassLoader().getResourceAsStream("store/" + name)) {
            assertNotNull(name, in);
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] b = new byte[8192];
            int n;
            while ((n = in.read(b)) > 0) out.write(b, 0, n);
            return out.toByteArray();
        }
    }

    private static String testKey() throws IOException {
        return new String(res("test_public.b64"), StandardCharsets.US_ASCII).trim();
    }

    @Test
    public void the_app_trusts_the_repository_key() throws Exception {
        // firmware/apps/sdk/store_public.pem is what the workflow checks the signing secret against.
        File pem = new File("../../firmware/apps/sdk/store_public.pem");
        if (!pem.exists()) pem = new File("../firmware/apps/sdk/store_public.pem");
        assertTrue("store_public.pem not found from " + new File(".").getAbsolutePath(), pem.exists());
        String b64 = new String(Files.readAllBytes(pem.toPath()), StandardCharsets.US_ASCII)
                .replaceAll("-----[A-Z ]+-----", "").replaceAll("\\s", "");
        assertEquals(b64, FoggStore.PUBLIC_KEY);
    }

    @Test
    public void an_openssl_signed_index_verifies() throws Exception {
        FoggStore.Index i = FoggStore.verify(res("index.json"), res("index.json.sig"), testKey(), 0);
        assertEquals(1, i.serial);
        assertEquals(1, i.apps.size());
        FoggStore.App a = i.byId(1);
        assertEquals("Notas", a.name);
        assertEquals("notas-1.fapp", a.file);
        assertTrue(a.about(true).startsWith("Páginas"));
        assertTrue(a.about(false).startsWith("Text pages"));
        FoggApps.Package p = FoggStore.checkPackage(a, res("notas-1.fapp"));
        assertEquals(1, p.appId);
    }

    @Test
    public void tampering_is_refused() throws Exception {
        byte[] json = res("index.json"), sig = res("index.json.sig");
        String k = testKey();
        // One byte of the index.
        byte[] bad = json.clone();
        int at = new String(json, StandardCharsets.UTF_8).indexOf("\"version\": 1") + 11;
        bad[at] = '9';
        refused(bad, sig, k, 0, "signature");
        // The real store key did not sign the fixture.
        refused(json, sig, FoggStore.PUBLIC_KEY, 0, "signature");
        // No signature, or garbage.
        refused(json, null, k, 0, "missing");
        refused(json, new byte[64], k, 0, "signature");
        // An older index than one already accepted (replay).
        refused(json, sig, k, 2, "older");
    }

    @Test
    public void a_package_must_be_the_one_the_index_lists() throws Exception {
        FoggStore.App a = FoggStore.verify(res("index.json"), res("index.json.sig"), testKey(), 0).byId(1);
        byte[] d = res("notas-1.fapp");
        d[d.length - 1] ^= 1;
        try {
            FoggStore.checkPackage(a, d);
            fail("a changed package was accepted");
        } catch (IOException e) {
            assertTrue(e.getMessage(), e.getMessage().contains("SHA-256"));
        }
    }

    @Test
    public void a_signed_index_with_bad_entries_is_still_refused() throws Exception {
        KeyPairGenerator g = KeyPairGenerator.getInstance("EC");
        g.initialize(new ECGenParameterSpec("secp256r1"));
        KeyPair kp = g.generateKeyPair();
        String pub = Base64.encodeToString(kp.getPublic().getEncoded(), Base64.NO_WRAP);
        String[] bad = {
                // a path instead of a file name
                "{\"format\":1,\"serial\":1,\"apps\":[{\"id\":1,\"name\":\"x\",\"version\":1,\"abi\":1,\"size\":1,\"ram\":1,"
                        + "\"file\":\"../x.fapp\",\"sha256\":\"" + new String(new char[64]).replace((char) 0, (char) 48) + "\"}]}",
                // another format
                "{\"format\":2,\"serial\":1,\"apps\":[]}",
        };
        for (String j : bad) {
            byte[] json = j.getBytes(StandardCharsets.UTF_8);
            Signature s = Signature.getInstance("SHA256withECDSA");
            s.initSign(kp.getPrivate());
            s.update(json);
            byte[] sig = s.sign();
            assertTrue(FoggStore.signatureOk(json, sig, pub));
            try {
                FoggStore.verify(json, sig, pub, 0);
                fail("accepted: " + j);
            } catch (IOException expected) {
            }
        }
        assertFalse(FoggStore.signatureOk(new byte[1], new byte[1], "not a key"));
    }

    private static void refused(byte[] json, byte[] sig, String key, int min, String why) {
        try {
            FoggStore.verify(json, sig, key, min);
            fail("accepted, expected: " + why);
        } catch (IOException e) {
            assertTrue(e.getMessage(), e.getMessage().contains(why));
        }
    }
}
