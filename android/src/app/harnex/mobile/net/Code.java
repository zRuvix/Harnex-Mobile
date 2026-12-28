package app.harnex.mobile.net;

import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.Arrays;
import java.util.Locale;

/** What is in the code that the server shows. The server's `pair.rs` writes it. */
public final class Code {
    private static final String LETTERS = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    public int keyKind, ssh, port;
    public byte[] key, seed;
    public String user, name;
    public String[] hosts;

    public static Code read(String text) throws Trouble {
        // It may come with the link around it.
        int start = text.toUpperCase(Locale.ROOT).indexOf("HX1");
        String clean = text.substring(Math.max(0, start)).replaceAll("[^0-9A-Za-z]", "").toUpperCase(Locale.ROOT).replace('O', '0').replace('I', '1').replace('L', '1');
        if (!clean.startsWith("HX1")) throw new Trouble("That is not a code from Harnex. It begins with HX1.");
        byte[] bytes = new byte[(clean.length() - 3) * 5 / 8];
        int held = 0, count = 0, at = 0;
        for (int i = 3; i < clean.length(); i++) {
            int value = LETTERS.indexOf(clean.charAt(i));
            if (value < 0) throw new Trouble("There is a letter in the code that does not belong there. Copy it once more.");
            held = held << 5 | value;
            count += 5;
            if (count >= 8) { count -= 8; bytes[at++] = (byte) (held >> count); }
        }
        if (bytes.length < 60) throw new Trouble("A part of the code is missing. Copy all of it.");
        byte[] body = Arrays.copyOf(bytes, bytes.length - 3), check = hash(body);
        for (int i = 0; i < 3; i++) if (check[i] != bytes[body.length + i]) throw new Trouble("The code is not complete, or a letter is wrong. Copy it once more.");
        if (body[0] != 1) throw new Trouble("This code is from a newer Harnex. Update the app first.");
        Code code = new Code();
        code.keyKind = body[1];
        code.key = Arrays.copyOfRange(body, 2, 34);
        code.seed = Arrays.copyOfRange(body, 34, 50);
        code.ssh = (body[50] & 255) << 8 | body[51] & 255;
        code.port = (body[52] & 255) << 8 | body[53] & 255;
        String[] words = new String[3];
        at = 54;
        for (int i = 0; i < 3; i++) { int size = body[at] & 255; words[i] = new String(body, at + 1, size, StandardCharsets.UTF_8); at += 1 + size; }
        code.user = words[0];
        code.hosts = words[1].split(",");
        code.name = words[2];
        return code;
    }

    static byte[] hash(byte[]... parts) {
        try {
            MessageDigest digest = MessageDigest.getInstance("SHA-256");
            for (byte[] part : parts) digest.update(part);
            return digest.digest();
        } catch (java.security.NoSuchAlgorithmException why) { throw new IllegalStateException(why); }
    }
    static String hex(byte[] bytes) {
        StringBuilder out = new StringBuilder();
        for (byte b : bytes) out.append(String.format("%02x", b & 255));
        return out.toString();
    }
    byte[] passingSeed() { return hash("harnex pair ssh 1".getBytes(StandardCharsets.UTF_8), seed); }
    String word() { return hex(hash("harnex pair word 1".getBytes(StandardCharsets.UTF_8), seed)); }
}
