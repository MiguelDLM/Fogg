package com.example.dialsender.ble;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

import java.util.Arrays;

/** The 07F5 requests and answers of firmware/mods/cards (also tested in jlufw-emu tests/cards_mod.rs). */
public class WatchCardsTest {
    private static final int[] FACTORY = {1, 4, 0, 3, 5, 2, 6, 8, 9};

    @Test
    public void requestsAreTheModsBytes() {
        assertArrayEquals(new byte[] {0}, WatchCards.readQuery());
        assertArrayEquals(new byte[] {1, 3, 5, 0, 6, 1, 4, 3, 2, 8, 9},
                WatchCards.setQuery(3, new int[] {5, 0, 6, 1, 4, 3, 2, 8, 9}));
    }

    @Test
    public void parsesTheFactoryAnswer() {
        byte[] p = {0, 1, 5, 9, 1, 4, 0, 3, 5, 2, 6, 8, 9};
        WatchCards.State s = WatchCards.parse(p);
        assertEquals(WatchCards.OK, s.status);
        assertEquals(5, s.shown);
        assertArrayEquals(FACTORY, s.order);
    }

    @Test
    public void refusesWhatIsNotAnAnswer() {
        assertNull(WatchCards.parse(null));
        assertNull(WatchCards.parse(new byte[0]));                                   // stock firmware
        assertNull(WatchCards.parse(new byte[] {0, 2, 5, 9, 1, 4, 0, 3, 5, 2, 6, 8, 9})); // format
        assertNull(WatchCards.parse(new byte[] {0, 1, 5, 9, 1, 1, 0, 3, 5, 2, 6, 8, 9})); // repeat
        assertNull(WatchCards.parse(new byte[] {0, 1, 10, 9, 1, 4, 0, 3, 5, 2, 6, 8, 9})); // n > 9
    }

    @Test
    public void validatesLists() {
        assertTrue(WatchCards.valid(0, FACTORY));
        assertTrue(WatchCards.valid(9, FACTORY));
        assertFalse(WatchCards.valid(10, FACTORY));
        int[] seven = FACTORY.clone();
        seven[0] = 7;                                                               // not a card id
        assertFalse(WatchCards.valid(3, seven));
        assertFalse(WatchCards.valid(3, Arrays.copyOf(FACTORY, 8)));
    }

    @Test(expected = IllegalArgumentException.class)
    public void neverSendsABadList() {
        WatchCards.setQuery(3, new int[] {1, 1, 0, 3, 5, 2, 6, 8, 9});
    }

    @Test
    public void composePutsShownFirst() {
        assertArrayEquals(new int[] {5, 0, 1, 4, 3, 2, 6, 8, 9},
                WatchCards.compose(Arrays.asList(5, 0), Arrays.asList(1, 4, 3, 2, 6, 8, 9)));
    }
}
