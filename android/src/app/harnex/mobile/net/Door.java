package app.harnex.mobile.net;

import java.io.Closeable;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.nio.charset.StandardCharsets;

/** A port on the phone itself that leads to a port of the server. Only the app's own page gets through. */
public final class Door implements Closeable {
    public interface Tunnel { Wire.Stream open(int port) throws IOException; }
    private final ServerSocket door;
    private final Tunnel tunnel;
    private final int port;
    private final String secret;

    /** `secret` is what the page's browser says in its user agent. Other apps on the phone do not know it. */
    public Door(Tunnel tunnel, int port, String secret) throws IOException {
        this.tunnel = tunnel; this.port = port; this.secret = secret;
        ServerSocket open;
        // The same number if it is free, because pages often name their own port.
        try { open = new ServerSocket(port < 1024 ? 0 : port, 50, InetAddress.getByName("127.0.0.1")); } catch (IOException taken) { open = new ServerSocket(0, 50, InetAddress.getByName("127.0.0.1")); }
        door = open;
        Thread thread = new Thread(this::listen, "door-" + port);
        thread.setDaemon(true);
        thread.start();
    }
    public int port() { return door.getLocalPort(); }

    private void listen() {
        while (!door.isClosed()) {
            try { java.net.Socket guest = door.accept(); Thread thread = new Thread(() -> serve(guest), "door"); thread.setDaemon(true); thread.start(); } catch (IOException closed) { return; }
        }
    }

    private void serve(java.net.Socket guest) {
        try (java.net.Socket open = guest) {
            open.setTcpNoDelay(true);
            InputStream in = open.getInputStream();
            OutputStream out = open.getOutputStream();
            String head = Socket.head(in);
            if (!head.contains(secret)) { say(out, 403, "This page belongs to another app"); return; }
            boolean up = head.toLowerCase(java.util.Locale.ROOT).contains("\nupgrade:");
            StringBuilder lines = new StringBuilder();
            for (String line : head.split("\r\n")) {
                String low = line.toLowerCase(java.util.Locale.ROOT);
                if (line.isEmpty() || !up && (low.startsWith("connection:") || low.startsWith("keep-alive:"))) continue;
                lines.append(low.startsWith("host:") ? "Host: localhost:" + port : line.replace(" " + secret, "")).append("\r\n");
            }
            // One question for each connection keeps this simple. The line below is fast enough.
            if (!up) lines.append("Connection: close\r\n");
            Wire.Stream far;
            try { far = tunnel.open(port); } catch (IOException why) { say(out, 502, why.getMessage()); return; }
            try {
                far.out.write(lines.append("\r\n").toString().getBytes(StandardCharsets.ISO_8859_1));
                far.out.flush();
                Thread there = new Thread(() -> { try { copy(in, far.out); } catch (IOException gone) { /* The page was left. */ } finally { if (up) far.close(); } }, "door-up");
                there.setDaemon(true);
                there.start();
                copy(far.in, out);
            } finally { far.close(); }
        } catch (IOException gone) { /* The page was left. */ }
    }
    private static void copy(InputStream from, OutputStream to) throws IOException {
        byte[] piece = new byte[32 * 1024];
        for (int count; (count = from.read(piece)) >= 0; ) { to.write(piece, 0, count); to.flush(); }
    }
    private static void say(OutputStream out, int code, String words) throws IOException {
        String page = "<!doctype html><meta name=viewport content='width=device-width'><body style='margin:0;display:grid;place-items:center;height:100vh;padding:24px;box-sizing:border-box;text-align:center;color:#fff;background:#000;font:18px/1.5 sans-serif'><p>" + words.replace("<", "&lt;") + "</p>";
        byte[] body = page.getBytes(StandardCharsets.UTF_8);
        out.write(("HTTP/1.1 " + code + " x\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: " + body.length + "\r\nConnection: close\r\n\r\n").getBytes(StandardCharsets.US_ASCII));
        out.write(body);
        out.flush();
    }
    @Override public void close() { try { door.close(); } catch (IOException why) { /* It is closed. */ } }
}
