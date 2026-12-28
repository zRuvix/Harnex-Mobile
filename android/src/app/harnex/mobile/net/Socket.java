package app.harnex.mobile.net;

import java.io.ByteArrayOutputStream;
import java.io.Closeable;
import java.io.DataInputStream;
import java.io.EOFException;
import java.io.IOException;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.security.SecureRandom;
import java.util.Base64;

/** A WebSocket over a stream that is there already. Only what Harnex needs of it. */
final class Socket implements Closeable {
    private final Wire.Stream stream;
    private final DataInputStream in;
    private final OutputStream out;
    private final SecureRandom random = new SecureRandom();

    Socket(Wire.Stream stream) throws IOException {
        this.stream = stream;
        in = new DataInputStream(new java.io.BufferedInputStream(stream.in, 32 * 1024));
        out = new java.io.BufferedOutputStream(stream.out, 16 * 1024);
        byte[] key = new byte[16];
        random.nextBytes(key);
        out.write(("GET /ws HTTP/1.1\r\nHost: harnex\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: " + Base64.getEncoder().encodeToString(key) + "\r\n\r\n").getBytes(StandardCharsets.US_ASCII));
        out.flush();
        String head = head(in);
        if (!head.contains(" 101 ")) throw new IOException("Harnex on the server did not understand the app");
    }

    /** The first lines of an answer, until the empty one. */
    static String head(java.io.InputStream in) throws IOException {
        ByteArrayOutputStream all = new ByteArrayOutputStream();
        int last = 0;
        for (int next; last != 0x0d0a0d0a; last = last << 8 | next) {
            next = in.read();
            if (next < 0) throw new EOFException("The server closed the connection");
            all.write(next);
            if (all.size() > 64 * 1024) throw new IOException("That is not an answer");
            if ((last << 8 | next) == 0x0d0a0d0a) break;
        }
        return all.toString("ISO-8859-1");
    }

    void send(String text) throws IOException { frame(1, text.getBytes(StandardCharsets.UTF_8)); }

    private synchronized void frame(int kind, byte[] data) throws IOException {
        out.write(0x80 | kind);
        if (data.length < 126) out.write(0x80 | data.length);
        else if (data.length < 65536) { out.write(0x80 | 126); out.write(data.length >> 8); out.write(data.length); }
        else { out.write(0x80 | 127); for (int i = 7; i >= 0; i--) out.write((int) ((long) data.length >> i * 8)); }
        byte[] mask = new byte[4];
        random.nextBytes(mask);
        out.write(mask);
        byte[] masked = new byte[data.length];
        for (int i = 0; i < data.length; i++) masked[i] = (byte) (data[i] ^ mask[i & 3]);
        out.write(masked);
        out.flush();
    }

    /** The next text, or null when the server said goodbye. */
    String read() throws IOException {
        ByteArrayOutputStream whole = new ByteArrayOutputStream();
        for (;;) {
            int first = in.readUnsignedByte(), second = in.readUnsignedByte();
            long size = second & 127;
            if (size == 126) size = in.readUnsignedShort(); else if (size == 127) size = in.readLong();
            if (size < 0 || size > 32 << 20 || (second & 128) != 0) throw new IOException("That is too much at once");
            byte[] data = new byte[(int) size];
            in.readFully(data);
            switch (first & 15) {
                case 8: return null;
                case 9: frame(10, data); break;
                case 10: break;
                default:
                    whole.write(data, 0, data.length);
                    if (whole.size() > 32 << 20) throw new IOException("That is too much at once");
                    if ((first & 128) != 0) return new String(whole.toByteArray(), StandardCharsets.UTF_8);
            }
        }
    }
    @Override public void close() { stream.close(); }
}
