package com.example.dialsender.ble;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;

import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.Map;

/** latest_thunder.json is the manufacturer server's real answer for the Kronos Thunder (2026-11-30). */
@RunWith(RobolectricTestRunner.class)
public class VendorFirmwareTest {

    private static String resource(String name) throws Exception {
        try (InputStream in = VendorFirmwareTest.class.getClassLoader().getResourceAsStream("vendor/" + name)) {
            return new String(in.readAllBytes(), StandardCharsets.UTF_8);
        }
    }

    @Test
    public void parsesTheServerAnswerForTheThunder() throws Exception {
        VendorFirmware.Info i = VendorFirmware.parse(resource("latest_thunder.json"));
        assertEquals("1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw", i.fileName);
        assertEquals(2003744, i.fileSize);
        assertEquals("0.0.6", i.version);
        assertTrue(i.fileUrl.startsWith("https://api-oss.iot-solution.net/"));
    }

    @Test
    public void unknownModelIsAFailureWithTheServerMessage() {
        VendorFirmware.Failure f = assertThrows(VendorFirmware.Failure.class, () -> VendorFirmware.parse(
                "{\"code\":3004,\"mesg\":\"Firmware information does not exist\",\"data\":null}"));
        assertEquals(3004, f.code);
        assertEquals("Firmware information does not exist", f.getMessage());
        assertTrue("the app tells the user in their language", f.noFirmware);
        assertFalse("an HTTP error is not 'no firmware'", new VendorFirmware.Failure(-1, "HTTP 500").noFirmware);
    }

    @Test
    public void onlyHttpsFirmwareOnTheManufacturersFileHost() {
        assertTrue(VendorFirmware.allowedUrl("https://api-oss.iot-solution.net/firmwareVersion/x.ufw"));
        assertFalse(VendorFirmware.allowedUrl("http://api-oss.iot-solution.net/firmwareVersion/x.ufw"));
        assertFalse(VendorFirmware.allowedUrl("https://evil.example/firmwareVersion/x.ufw"));
        assertFalse(VendorFirmware.allowedUrl("https://api-oss.iot-solution.net.evil.example/x.ufw"));
        assertFalse(VendorFirmware.allowedUrl("https://api-oss.iot-solution.net/firmwareVersion/x.apk"));
        assertThrows(VendorFirmware.Failure.class, () -> VendorFirmware.parse(
                "{\"code\":0,\"data\":{\"fileName\":\"a.ufw\",\"fileSize\":10,\"fileUrl\":\"https://evil.example/a.ufw\",\"version\":\"1\"}}"));
    }

    @Test
    public void theRequestCarriesTheModelAndNoMac() {
        Map<String, String> f = VendorFirmware.form("Kronos Thunder", "G6_NEW_Kronos_Thunder");
        assertEquals("Kronos Thunder", f.get("bleName"));
        assertEquals("G6_NEW_Kronos_Thunder", f.get("flag"));
        assertEquals("", f.get("macAddress"));
        assertTrue(VendorFirmware.encode(f).contains("bleName=Kronos+Thunder"));
    }
}
