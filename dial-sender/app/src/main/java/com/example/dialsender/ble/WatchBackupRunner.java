package com.example.dialsender.ble;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.util.Arrays;

/**
 * Reads the font and the UI pack into {@link WatchBackup#dir}, one {@link WatchBackup#CHUNK} at a time,
 * and keeps what it read: stopping (or losing the connection) and starting again goes on from there.
 *
 * <p>Per pack: its header gives the length; the bytes go to {@code <file>.part}; then the pack is verified
 * ({@link WatchBackup#verify}), the font is read a second time and compared, and only then is the file
 * renamed to its final name. The manifest is written after both packs, so a backup either is complete and
 * verified or does not count.
 *
 * <p>Single-threaded: every call and callback runs on the thread {@link Reader} answers on (the main
 * thread for {@link BleManager}).
 */
public final class WatchBackupRunner {
    /** Retries of one request before giving up (the backup can be resumed later). */
    static final int MAX_RETRIES = 8;

    public interface Reader {
        /** Sends a 07F0 query; {@code cb} gets the answer's payload, or {@code null} on no answer. */
        void read(byte[] query, BleManager.AppsReply cb);
    }

    public interface Listener {
        /** {@code checking}: the font's second read. */
        void onProgress(WatchBackup.Part part, long done, long total, boolean checking);

        /** {@code error} is {@code null} on success. */
        void onDone(String error);
    }

    private final Reader reader;
    private final File dir;
    private final String flag;
    private final Listener listener;
    private final long now;

    private WatchBackup.Part part;
    private int len;
    private long done;
    private boolean checking;
    private int retries;
    private boolean running, cancelled;
    private FileOutputStream out;
    private byte[] data; // the font while it is read again

    public WatchBackupRunner(Reader reader, File dir, String flag, Listener listener, long now) {
        this.reader = reader;
        this.dir = dir;
        this.flag = flag;
        this.listener = listener;
        this.now = now;
    }

    public boolean isRunning() {
        return running;
    }

    public void start() {
        if (running) return;
        if (!dir.isDirectory() && !dir.mkdirs()) {
            listener.onDone("cannot create " + dir);
            return;
        }
        running = true;
        cancelled = false;
        nextPart(null);
    }

    /** Stops after the request in flight; what was read is kept. */
    public void cancel() {
        cancelled = true;
    }

    private void nextPart(WatchBackup.Part after) {
        WatchBackup.Part[] all = WatchBackup.Part.values();
        int i = after == null ? 0 : after.ordinal() + 1;
        // Skip packs already finished: their file exists and verifies.
        for (; i < all.length; i++) {
            File f = new File(dir, all[i].file);
            if (!f.isFile()) break;
            try {
                if (WatchBackup.verify(all[i], WatchBackup.readFile(f)) != null) break;
            } catch (IOException e) {
                break;
            }
        }
        if (i == all.length) {
            try {
                WatchBackup.writeManifest(dir, flag, now);
            } catch (Exception e) {
                finish("manifest: " + e.getMessage());
                return;
            }
            finish(null);
            return;
        }
        part = all[i];
        checking = false;
        data = null;
        retries = 0;
        readHead();
    }

    private void readHead() {
        if (stopIfCancelled()) return;
        int addr = part.addr;
        reader.read(WatchBackup.query(WatchBackup.REGION_EXT, addr, WatchBackup.HEAD), p -> {
            byte[] head;
            try {
                head = WatchBackup.parseReply(p, WatchBackup.REGION_EXT, addr, WatchBackup.HEAD);
                len = WatchBackup.declaredLength(part, head);
            } catch (IOException e) {
                if (retry(e)) readHead();
                return;
            }
            retries = 0;
            File pf = WatchBackup.partial(dir, part);
            if (pf.length() > len && !pf.delete()) {
                finish("cannot reset " + pf);
                return;
            }
            done = pf.length();
            try {
                out = new FileOutputStream(pf, true);
            } catch (IOException e) {
                finish(e.getMessage());
                return;
            }
            listener.onProgress(part, done, len, false);
            readChunk();
        });
    }

    private void readChunk() {
        if (stopIfCancelled()) return;
        if (done >= len) {
            partRead();
            return;
        }
        int addr = part.addr + (int) done;
        int n = (int) Math.min(WatchBackup.CHUNK, len - done);
        reader.read(WatchBackup.query(WatchBackup.REGION_EXT, addr, n), p -> {
            byte[] d;
            try {
                d = WatchBackup.parseReply(p, WatchBackup.REGION_EXT, addr, n);
            } catch (IOException e) {
                if (retry(e)) readChunk();
                return;
            }
            retries = 0;
            if (checking) {
                if (!Arrays.equals(d, Arrays.copyOfRange(data, (int) done, (int) done + n))) {
                    // Two reads disagree: start the font over.
                    WatchBackup.partial(dir, part).delete();
                    finish(String.format("font: two reads differ at 0x%X; read it again", addr));
                    return;
                }
            } else {
                try {
                    out.write(d);
                } catch (IOException e) {
                    finish(e.getMessage());
                    return;
                }
            }
            done += n;
            listener.onProgress(part, done, len, checking);
            readChunk();
        });
    }

    private void partRead() {
        if (checking) {
            promote();
            return;
        }
        closeOut();
        File pf = WatchBackup.partial(dir, part);
        byte[] d;
        try {
            d = WatchBackup.readFile(pf);
        } catch (IOException e) {
            finish(e.getMessage());
            return;
        }
        String why = WatchBackup.verify(part, d);
        if (why != null) {
            // Never keep a pack that does not verify: the next run reads it from scratch.
            pf.delete();
            finish(why);
            return;
        }
        if (part == WatchBackup.Part.FONT) {
            data = d;
            checking = true;
            done = 0;
            listener.onProgress(part, 0, len, true);
            readChunk();
            return;
        }
        promote();
    }

    private void promote() {
        File pf = WatchBackup.partial(dir, part);
        File f = new File(dir, part.file);
        if (f.exists() && !f.delete() || !pf.renameTo(f)) {
            finish("cannot keep " + f);
            return;
        }
        data = null;
        nextPart(part);
    }

    /** {@code true} to try again; {@code false} when it has already finished with the error. */
    private boolean retry(IOException e) {
        if (e instanceof WatchBackup.Fatal || ++retries > MAX_RETRIES) {
            finish(e.getMessage());
            return false;
        }
        return !stopIfCancelled();
    }

    private boolean stopIfCancelled() {
        if (!cancelled) return false;
        finish("cancelled");
        return true;
    }

    private void closeOut() {
        if (out == null) return;
        try {
            out.getFD().sync();
            out.close();
        } catch (IOException ignored) {
        }
        out = null;
    }

    private void finish(String error) {
        closeOut();
        data = null;
        if (!running) return;
        running = false;
        listener.onDone(error);
    }
}
