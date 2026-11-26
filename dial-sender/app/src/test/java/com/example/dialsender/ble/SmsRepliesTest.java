package com.example.dialsender.ble;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;

import org.junit.Test;

import java.util.Arrays;

/** Formats checked in the emulator: facts.rs sms_*, the_chosen_reply_*, a_message_*. */
public class SmsRepliesTest {
    @Test
    public void sixtyOneBytesEachFiveAtMost() {
        byte[] b = SmsReplies.encode(Arrays.asList("a", "b", "c", "d", "e", "f"));
        assertEquals(5 * 61, b.length);
        assertEquals(2, b[61]);
        assertEquals('b', b[62]);
    }

    @Test
    public void textIsCutOnACharacter() {
        String s = "ñ".repeat(40);
        assertEquals(60, SmsReplies.utf8(s, 60).length);
        assertEquals(58, SmsReplies.utf8("a" + s, 60).length - 1);
    }

    @Test
    public void theChoiceComesBackWithTheNumber() {
        SmsReplies.Chosen c = SmsReplies.parse(new byte[] { 9, '6', '0', '0', '1', '2', '3' });
        assertEquals(9, c.id);
        assertEquals("600123", c.number);
        assertNull(SmsReplies.parse(new byte[] { 9 }));
    }

    @Test
    public void numbersInTitles() {
        assertEquals(true, SmsReplies.isNumber("+34 600 12-34"));
        assertEquals(false, SmsReplies.isNumber("Ana"));
    }
}
