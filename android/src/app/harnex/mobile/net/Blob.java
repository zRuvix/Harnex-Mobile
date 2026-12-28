package app.harnex.mobile.net;

import java.io.ByteArrayOutputStream;
import java.math.BigInteger;
import java.nio.charset.StandardCharsets;

/** Pieces with their length in front, which is how SSH writes nearly everything. */
final class Blob {
    private final byte[] bytes;
    private int at;
    Blob(byte[] bytes) { this.bytes = bytes; }
    byte[] next() {
        int size = (bytes[at] & 255) << 24 | (bytes[at + 1] & 255) << 16 | (bytes[at + 2] & 255) << 8 | bytes[at + 3] & 255;
        if (size < 0 || size > bytes.length - at - 4) throw new IllegalArgumentException("cut");
        byte[] out = java.util.Arrays.copyOfRange(bytes, at + 4, at + 4 + size);
        at += 4 + size;
        return out;
    }
    static byte[] of(Object... parts) {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        for (Object part : parts) {
            byte[] piece = part instanceof String ? ((String) part).getBytes(StandardCharsets.UTF_8) : part instanceof BigInteger ? ((BigInteger) part).toByteArray() : (byte[]) part;
            out.write(piece.length >> 24); out.write(piece.length >> 16); out.write(piece.length >> 8); out.write(piece.length);
            out.write(piece, 0, piece.length);
        }
        return out.toByteArray();
    }
}
