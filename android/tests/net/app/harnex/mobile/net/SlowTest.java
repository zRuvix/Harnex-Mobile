package app.harnex.mobile.net;

import com.jcraft.jsch.ChannelExec;
import java.io.*;
import java.net.ServerSocket;
import java.nio.file.*;
import java.security.interfaces.ECPublicKey;
import java.util.*;
import java.util.concurrent.*;
import org.json.JSONObject;

/**
 * Does everything arrive as it was sent, also when the line is slow, uneven or breaks?
 *   java -Dhost=127.0.0.1 -Dport=2223 -Duser=harnextest [-Dfar=no] SlowTest KEY-FILE HARNEX.gz bytes|install
 * `slow_line.py` is the bad line. With -Dfar=yes the server is another machine, so the tunnel test is left out.
 */
public final class SlowTest {
    static final Random DICE = new Random(7);
    static byte[] noise(int size) { byte[] out = new byte[size]; DICE.nextBytes(out); return out; }
    static String sum(byte[] of) { return Code.hex(Code.hash(of)); }
    static Wire.Way way(String key) throws Exception {
        Wire.Way way = new Wire.Way();
        way.host = System.getProperty("host", "127.0.0.1"); way.port = Integer.getInteger("port", 2223); way.user = System.getProperty("user", "harnextest"); way.trust = new NetTest.Steps();
        way.identity = Setup.identity(new String(Files.readAllBytes(Paths.get(key))), null);
        return way;
    }

    public static void main(String[] args) throws Exception {
        if (args[2].equals("bytes")) bytes(args[0]); else install(args[0], args[1]);
        System.exit(0);
    }

    static void bytes(String key) throws Exception {
        Wire wire = Wire.open(way(key));
        for (int step : new int[]{32 * 1024, 3000}) {
            byte[] all = noise(3 << 20);
            ChannelExec exec = (ChannelExec) wire.session.openChannel("exec");
            exec.setCommand("sha256sum");
            InputStream out = exec.getInputStream();
            OutputStream in = exec.getOutputStream();
            exec.connect();
            for (int i = 0; i < all.length; i += step) in.write(all, i, Math.min(step, all.length - i));
            in.close();
            NetTest.is(new String(out.readAllBytes()).startsWith(sum(all)), "3 MB of noise arrive whole, " + step + " at a time");
        }
        ChannelExec exec = (ChannelExec) wire.session.openChannel("exec");
        exec.setCommand("head -c 3000000 /dev/urandom > /tmp/harnex-noise; sha256sum < /tmp/harnex-noise | cut -c1-64; cat /tmp/harnex-noise; rm /tmp/harnex-noise");
        InputStream out = exec.getInputStream();
        exec.connect();
        byte[] got = out.readAllBytes();
        NetTest.is(new String(got, 0, 64).equals(sum(Arrays.copyOfRange(got, 65, got.length))), "and come back whole");
        wire.close();
    }

    static void install(String key, String file) throws Exception {
        Setup.Login login = new Setup.Login();
        Wire.Way way = way(key);
        login.host = way.host; login.port = way.port; login.user = way.user; login.device = "Slow phone"; login.key = new String(Files.readAllBytes(Paths.get(key)));
        NetTest.Steps steps = new NetTest.Steps();
        long began = System.currentTimeMillis();
        Spot spot = new Setup().install(login, NetTest.programs(file), NetTest::made, steps);
        NetTest.is(!spot.token.isEmpty(), "sets the server up in " + (System.currentTimeMillis() - began) / 1000 + " s, " + steps.parts + " pieces, " + steps.seen);

        NetTest.Hears ear = new NetTest.Hears();
        Link link = new Link(spot, Keys.lasting(NetTest.pair.getPrivate(), (ECPublicKey) NetTest.pair.getPublic()), ear);
        link.start();
        ear.wait("hello", 60);
        System.out.println("      " + ear.state.optString("arch") + " " + ear.state.optString("version"));
        if (System.getProperty("breaks") == null) {
            // Many at once, as when a picture is sent while somebody types in the terminal.
            byte[][] pieces = new byte[4][];
            for (int i = 0; i < pieces.length; i++) {
                pieces[i] = noise(400_000);
                String text = new JSONObject().put("i", 10 + i).put("m", "file.put").put("p", new JSONObject().put("path", "~/harnex-noise-" + i).put("from", 0).put("data", Base64.getEncoder().encodeToString(pieces[i])).put("last", true)).toString();
                new Thread(() -> link.send(text)).start();
            }
            for (int i = 0; i < pieces.length; i++) NetTest.is(!ear.wait("{\"i\":1", 60).contains("\"e\""), "a piece of a file went through");
            for (int i = 0; i < pieces.length; i++) {
                link.send("{\"i\":" + (30 + i) + ",\"m\":\"file.piece\",\"p\":{\"path\":\"~/harnex-noise-" + i + "\",\"from\":0}}");
                byte[] back = Base64.getDecoder().decode(new JSONObject(ear.wait("{\"i\":" + (30 + i), 60)).getJSONObject("r").getString("data"));
                NetTest.is(sum(back).equals(sum(Arrays.copyOf(pieces[i], back.length))) && back.length > 100_000, "and is the same there");
                link.send("{\"i\":" + (50 + i) + ",\"m\":\"file.delete\",\"p\":{\"path\":\"~/harnex-noise-" + i + "\"}}");
            }
            if (!System.getProperty("far", "no").equals("yes")) tunnel(link);
        }
        link.stop();
    }

    /** A page of the server that takes an upload, through the door for previews. */
    static void tunnel(Link link) throws Exception {
        try (ServerSocket echo = new ServerSocket(0)) {
            new Thread(() -> { try (java.net.Socket guest = echo.accept()) { byte[] all = new DataInputStream(guest.getInputStream()).readNBytes(2 << 20); guest.getOutputStream().write(all); guest.getOutputStream().flush(); Thread.sleep(8000); } catch (Exception gone) { /* Over. */ } }).start();
            byte[] all = noise(2 << 20);
            try (Wire.Stream stream = link.tunnel(echo.getLocalPort())) {
                new Thread(() -> { try { stream.out.write(all); stream.out.flush(); } catch (IOException gone) { /* Told below. */ } }).start();
                NetTest.is(sum(new DataInputStream(stream.in).readNBytes(all.length)).equals(sum(all)), "2 MB go through a tunnel and back, unchanged");
            }
        }
    }
}
