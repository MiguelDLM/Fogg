package com.example.dialsender.pet;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.Map;

/**
 * A species as the app ships it: {@code assets/pets/<id>/} with {@code species.json}, a native PNG per
 * sprite (for the phone's screens) and the watch's scaled RLE (made by
 * {@code firmware/apps/mascota/art/pack_species.py}).
 */
public final class PetSpecies {

    /** Species the app knows, in the order it offers them. */
    public static final String[] IDS = { "magdymon" };

    public static final class Sprite {
        public final int w, h, size;

        Sprite(int w, int h, int size) {
            this.w = w;
            this.h = h;
            this.size = size;
        }
    }

    public final String id, name;
    public final int scale;
    public final Map<String, Sprite> sprites;

    PetSpecies(String id, String name, int scale, Map<String, Sprite> sprites) {
        this.id = id;
        this.name = name;
        this.scale = scale;
        this.sprites = sprites;
    }

    static PetSpecies parse(String json) throws JSONException {
        JSONObject o = new JSONObject(json);
        JSONObject sp = o.getJSONObject("sprites");
        Map<String, Sprite> m = new LinkedHashMap<>();
        for (Iterator<String> it = sp.keys(); it.hasNext(); ) {
            String k = it.next();
            JSONObject s = sp.getJSONObject(k);
            m.put(k, new Sprite(s.getInt("w"), s.getInt("h"), s.getInt("size")));
        }
        return new PetSpecies(o.getString("id"), o.getString("name"), o.getInt("scale"), m);
    }

    /** The species {@code id}, or null if the app does not ship it. */
    public static PetSpecies load(Context c, String id) {
        try {
            return parse(new String(read(c, "pets/" + id + "/species.json"), StandardCharsets.UTF_8));
        } catch (IOException | JSONException e) {
            return null;
        }
    }

    /** The watch's RLE of a sprite, checked against the size the index gives. */
    public byte[] rle(Context c, String sprite) throws IOException {
        Sprite s = sprites.get(sprite);
        if (s == null)
            throw new IOException("no sprite " + sprite + " in " + id);
        byte[] b = read(c, "pets/" + id + "/" + sprite + ".rle");
        if (b.length != s.size)
            throw new IOException(sprite + ".rle: " + b.length + " B, index says " + s.size);
        return b;
    }

    /** The native pixel-art image, or null. Draw it scaled without filtering. */
    public Bitmap preview(Context c, String sprite) {
        try (InputStream in = c.getAssets().open("pets/" + id + "/" + sprite + ".png")) {
            return BitmapFactory.decodeStream(in);
        } catch (IOException e) {
            return null;
        }
    }

    private static byte[] read(Context c, String path) throws IOException {
        try (InputStream in = c.getAssets().open(path)) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buf = new byte[8192];
            int n;
            while ((n = in.read(buf)) > 0)
                out.write(buf, 0, n);
            return out.toByteArray();
        }
    }
}
