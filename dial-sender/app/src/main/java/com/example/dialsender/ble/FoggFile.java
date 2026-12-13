package com.example.dialsender.ble;

/**
 * What a file shared to Fogg (or opened with it) is, decided from its bytes, not its name: chats and file
 * managers rename files and report them all as application/octet-stream.
 */
public final class FoggFile {
    public enum Kind { APP, FIRMWARE, DIAL, UNKNOWN }

    private FoggFile() {}

    public static Kind detect(byte[] d) {
        if (d == null || d.length < 4) return Kind.UNKNOWN;
        // .fapp: "FPK1" magic (FoggApps.Package).
        if (d[0] == 'F' && d[1] == 'P' && d[2] == 'K' && d[3] == '1') return Kind.APP;
        // .ufw: the header and the entry list carry CRCs; any later problem (other chip, other watch) is
        // still a firmware, and the firmware screen explains why it refuses it.
        UfwFile u = UfwFile.check(d);
        if (u.problem != UfwFile.TOO_SHORT && u.problem != UfwFile.BAD_HEADER && u.problem != UfwFile.BAD_LIST)
            return Kind.FIRMWARE;
        if (DialStore.headerProblem(d) == null) return Kind.DIAL;
        return Kind.UNKNOWN;
    }
}
