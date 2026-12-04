package com.example.dialsender.update;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import org.json.JSONException;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;

@RunWith(RobolectricTestRunner.class)
public class AppReleaseTest {

    /** The shape of GET /repos/MiguelDLM/Fogg/releases/latest (fields trimmed). */
    private static final String LATEST = "{"
            + "\"tag_name\": \"v0.9.0\", \"name\": \"Fogg v0.9.0\", \"draft\": false, \"prerelease\": false,"
            + "\"html_url\": \"https://github.com/MiguelDLM/Fogg/releases/tag/v0.9.0\","
            + "\"body\": \"- Mascota\\n- Actualizaciones\","
            + "\"assets\": [{\"name\": \"notes.txt\", \"state\": \"uploaded\", \"size\": 10,"
            + "  \"browser_download_url\": \"https://example.invalid/notes.txt\"},"
            + " {\"name\": \"dial-sender-v0.9.0.apk\", \"state\": \"uploaded\", \"size\": 107166361,"
            + "  \"digest\": \"sha256:327ECB84742405D0A6F07BEBBC432707AFAFCC441B0E76C788DB1D9C621020A2\","
            + "  \"browser_download_url\": \"https://github.com/MiguelDLM/Fogg/releases/download/v0.9.0/dial-sender-v0.9.0.apk\"}]}";

    @Test
    public void readsTheLatestRelease() throws Exception {
        AppRelease r = AppRelease.parse(LATEST);
        assertEquals("v0.9.0", r.tag);
        assertEquals("0.9.0", r.version);
        assertEquals("dial-sender-v0.9.0.apk", r.apkName);
        assertEquals(107166361L, r.apkSize);
        assertEquals("327ecb84742405d0a6f07bebbc432707afafcc441b0e76c788db1d9c621020a2", r.apkSha256);
        assertTrue(r.apkUrl.endsWith("/v0.9.0/dial-sender-v0.9.0.apk"));
        assertTrue(r.notes.contains("Mascota"));
        assertTrue(r.isNewerThan("0.8.2"));
        assertFalse(r.isNewerThan("0.9.0"));
        assertFalse(r.isNewerThan("0.10.0"));
    }

    @Test
    public void aReleaseWithoutApkOrDigestStillParses() throws Exception {
        AppRelease r = AppRelease.parse("{\"tag_name\": \"v1.0\", \"assets\": [{\"name\": \"x.apk\", \"state\": \"uploaded\","
                + "\"size\": 5, \"browser_download_url\": \"u\"}]}");
        assertNull(r.apkSha256);
        assertEquals("u", r.apkUrl);
        r = AppRelease.parse("{\"tag_name\": \"v1.0\", \"assets\": []}");
        assertNull(r.apkUrl);
        // An upload still in progress is not offered.
        r = AppRelease.parse("{\"tag_name\": \"v1.0\", \"assets\": [{\"name\": \"x.apk\", \"state\": \"starter\","
                + "\"size\": 5, \"browser_download_url\": \"u\"}]}");
        assertNull(r.apkUrl);
    }

    @Test
    public void draftsAndPrereleasesAreNotOffered() {
        for (String flag : new String[] { "draft", "prerelease" }) {
            try {
                AppRelease.parse("{\"tag_name\": \"v9\", \"" + flag + "\": true, \"assets\": []}");
                fail(flag);
            } catch (JSONException expected) {
                // not a published release
            }
        }
    }

    @Test
    public void versionsCompareNumerically() {
        assertTrue(AppRelease.compare("0.10.0", "0.9.9") > 0);
        assertTrue(AppRelease.compare("v0.9", "0.8.2") > 0);
        assertEquals(0, AppRelease.compare("0.9", "0.9.0"));
        assertEquals(0, AppRelease.compare("v1.2.3", "1.2.3"));
        assertEquals(0, AppRelease.compare("0.9.0-beta", "0.9.0"));
        assertTrue(AppRelease.compare("1.0.0", "0.99.99") > 0);
        assertTrue(AppRelease.compare("0.8.1", "0.8.2") < 0);
        assertEquals(0, AppRelease.compare("", "0"));
    }

    /** Must match app/build.gradle's appVersionCode: each release installs over the previous one. */
    @Test
    public void versionCodesGrowWithTheVersion() {
        assertEquals(802, AppRelease.versionCode("0.8.2"));
        assertEquals(900, AppRelease.versionCode("v0.9.0"));
        assertEquals(10203, AppRelease.versionCode("1.2.3-rc1"));
        assertEquals(10000, AppRelease.versionCode("1"));
        String[] order = { "0.8.2", "0.9.0", "0.9.1", "0.10.0", "1.0.0", "1.0.10", "2.0.0" };
        for (int i = 1; i < order.length; i++)
            assertTrue(order[i], AppRelease.versionCode(order[i]) > AppRelease.versionCode(order[i - 1]));
        // Above the versionCode every release so far shipped with (10).
        assertTrue(AppRelease.versionCode("0.8.2") > 10);
    }
}
