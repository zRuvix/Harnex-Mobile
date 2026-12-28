package app.harnex.mobile.net;

import com.jcraft.jsch.ChannelDirectTCPIP;
import com.jcraft.jsch.HostKey;
import com.jcraft.jsch.HostKeyRepository;
import com.jcraft.jsch.Identity;
import com.jcraft.jsch.JSch;
import com.jcraft.jsch.JSchException;
import com.jcraft.jsch.Session;
import com.jcraft.jsch.UserInfo;
import java.io.Closeable;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.Base64;

/** The SSH connection to a server. Everything goes through it, so nothing has to be open but SSH. */
public final class Wire implements Closeable {
    static {
        // What Android does not have, or not on every version.
        JSch.setConfig("ssh-ed25519", Ed25519.Check.class.getName());
        JSch.setConfig("keypairgen.eddsa", Ed25519.Make.class.getName());
        JSch.setConfig("keypairgen_fromprivate.eddsa", Ed25519.Make.class.getName());
        JSch.setConfig("xdh", X25519.class.getName());
        JSch.setConfig("kex", "curve25519-sha256,curve25519-sha256@libssh.org,ecdh-sha2-nistp256,ecdh-sha2-nistp384,ecdh-sha2-nistp521,diffie-hellman-group16-sha512,diffie-hellman-group18-sha512,diffie-hellman-group14-sha256,diffie-hellman-group-exchange-sha256");
        JSch.setConfig("CheckKexes", "");
        JSch.setConfig("CheckSignatures", "");
    }

    /** Asked for the key of a server nobody knows yet. It may wait for the person. */
    public interface Trust { boolean ask(String kind, String fingerprint); }

    /** How to log in, and what is known of the server. */
    public static final class Way {
        public String host, user, password;
        public int port = 22;
        public Identity identity;
        /** SHA-256 of the key the server has to have, in base64. Without it, `trust` is asked. */
        public String key;
        public int keyKind;
        public Trust trust;
    }

    public final Session session;
    private Wire(Session session) { this.session = session; }

    public static Wire open(Way way) throws Trouble {
        JSch ssh = new JSch();
        Known known = new Known(way);
        ssh.setHostKeyRepository(known);
        try {
            if (way.identity != null) ssh.addIdentity(way.identity, null);
            Session session = ssh.getSession(way.user, way.host, way.port);
            session.setConfig("StrictHostKeyChecking", "yes");
            String kinds = way.keyKind == 1 ? "ecdsa-sha2-nistp256" : way.keyKind == 2 ? "ssh-ed25519" : way.keyKind == 3 ? "rsa-sha2-512,rsa-sha2-256" : "ecdsa-sha2-nistp256,ssh-ed25519,rsa-sha2-512,rsa-sha2-256,ecdsa-sha2-nistp384,ecdsa-sha2-nistp521";
            session.setConfig("server_host_key", kinds);
            session.setConfig("PreferredAuthentications", way.password != null ? "password,keyboard-interactive" : "publickey");
            // Never with compression. When the line is slower than the app, JSch splits a packet, and its
            // compressor then writes over the half that still waits. The other side gets damaged data.
            session.setConfig("compression.s2c", "none");
            session.setConfig("compression.c2s", "none");
            if (way.password != null) { session.setPassword(way.password); session.setUserInfo(new Quiet(way.password)); }
            session.setDaemonThread(true);
            // A phone that lost its network notices within a minute.
            session.setServerAliveInterval(20_000);
            session.setServerAliveCountMax(2);
            session.connect(15_000);
            Wire wire = new Wire(session);
            wire.key = known.key;
            return wire;
        } catch (JSchException why) {
            throw known.refused ? new Trouble(known.asked ? "You said that this is not your server." : "Another machine answers at this address, not your server. If you set the server up anew, take it off this phone and pair it again.", true) : trouble(why, way);
        }
    }

    /** What went wrong, in words. Android and Java name the same thing differently, so everything they say is looked at. */
    static Trouble trouble(Throwable why, Way way) {
        StringBuilder all = new StringBuilder();
        for (Throwable each = why; each != null && all.length() < 4000; each = each.getCause()) all.append(each.getClass().getSimpleName()).append(' ').append(each.getMessage()).append('\n');
        String words = all.toString();
        if (has(words, "Auth fail", "Auth cancel", "USERAUTH fail", "Too many authentication"))
            return sure(way.key != null && way.keyKind != 0 ? "The server does not let this phone in any more. It was taken off there, or its key was changed." : way.password != null ? "The user or the password is not right. Many servers take only a key." : "The server does not take this key for the user " + way.user + ". Check both.");
        String at = way.host + ", port " + way.port;
        if (has(words, "UnknownHost", "EAI_", "Unable to resolve")) return new Trouble("There is no server at " + way.host + ", or this phone has no internet. Check the address.");
        if (has(words, "refused", "ECONNREFUSED")) return new Trouble("Nothing takes SSH at " + at + ". Check the SSH port: it is " + (way.port == 22 ? "22 on most servers, but yours may use another one" : "22 on most servers, and you wrote " + way.port) + ". It is the same one that your other SSH app uses.");
        if (has(words, "unreachable", "EHOSTUNREACH", "ENETUNREACH", "NoRouteToHost", "No route")) return new Trouble("This phone cannot reach " + at + " right now. Check the address and the internet of the phone.");
        if (has(words, "timeout", "timed out", "ETIMEDOUT", "socket is not established")) return new Trouble("There is no answer from " + at + ". Check the address and the port, and whether the server is on. Its firewall has to let SSH through.");
        if (has(words, "Algorithm negotiation fail")) return new Trouble("This phone and the server have no common way to talk securely.", true);
        if (has(words, "reset", "ECONNRESET", "EPIPE", "Broken pipe", "closed by foreign host", "End of IO", "EOF", "abort", "ECONNABORTED")) return new Trouble("The connection to " + at + " broke while it began. The internet of the phone may be weak right now.");
        if (has(words, "invalid server's version", "Invalid SSH")) return new Trouble("What answers at " + at + " is not SSH. Check the port.");
        return new Trouble("The connection to " + at + " did not come about: " + why.getMessage());
    }
    private static boolean has(String words, String... some) { for (String each : some) if (words.contains(each)) return true; return false; }

    private static Trouble sure(String words) { Trouble trouble = new Trouble(words, true); trouble.sure = true; return trouble; }

    /** A stream to a port on the server itself. */
    public Stream to(int port) throws IOException {
        try {
            ChannelDirectTCPIP channel = (ChannelDirectTCPIP) session.openChannel("direct-tcpip");
            channel.setHost("127.0.0.1");
            channel.setPort(port);
            channel.setOrgIPAddress("127.0.0.1");
            channel.setOrgPort(0);
            InputStream in = channel.getInputStream();
            OutputStream out = channel.getOutputStream();
            channel.connect(12_000);
            return new Stream(in, out, channel);
        } catch (JSchException why) { throw new IOException(why.getMessage(), why); }
    }

    public boolean isOpen() { return session.isConnected(); }
    @Override public void close() { session.disconnect(); }

    public static final class Stream implements Closeable {
        public final InputStream in;
        public final OutputStream out;
        private final com.jcraft.jsch.Channel channel;
        Stream(InputStream in, OutputStream out, com.jcraft.jsch.Channel channel) { this.in = in; this.out = out; this.channel = channel; }
        @Override public void close() { channel.disconnect(); }
    }

    /** The key of the server that answered, as `Way.key` wants it. */
    public String key;

    private static final class Known implements HostKeyRepository {
        private final Way way;
        String key;
        boolean refused, asked;
        Known(Way way) { this.way = way; }
        @Override public int check(String host, byte[] key) {
            String hash = Base64.getEncoder().encodeToString(Code.hash(key));
            this.key = hash;
            if (way.key != null) {
                if (java.security.MessageDigest.isEqual(hash.getBytes(), way.key.getBytes())) return OK;
                refused = true;
                return CHANGED;
            }
            asked = true;
            String kind = new String(new Blob(key).next(), java.nio.charset.StandardCharsets.UTF_8);
            if (way.trust != null && way.trust.ask(kind, "SHA256:" + hash.replace("=", ""))) return OK;
            refused = true;
            return NOT_INCLUDED;
        }
        @Override public void add(HostKey key, UserInfo info) {}
        @Override public void remove(String host, String type) {}
        @Override public void remove(String host, String type, byte[] key) {}
        @Override public String getKnownHostsRepositoryID() { return "harnex"; }
        @Override public HostKey[] getHostKey() { return new HostKey[0]; }
        @Override public HostKey[] getHostKey(String host, String type) { return new HostKey[0]; }
    }

    /** Some servers ask for the password as a question. */
    private static final class Quiet implements UserInfo, com.jcraft.jsch.UIKeyboardInteractive {
        private final String password;
        Quiet(String password) { this.password = password; }
        @Override public String getPassphrase() { return null; }
        @Override public String getPassword() { return password; }
        @Override public boolean promptPassword(String words) { return true; }
        @Override public boolean promptPassphrase(String words) { return false; }
        @Override public boolean promptYesNo(String words) { return false; }
        @Override public void showMessage(String words) {}
        @Override public String[] promptKeyboardInteractive(String where, String name, String what, String[] asks, boolean[] shown) { return asks.length == 1 && !shown[0] ? new String[]{password} : asks.length == 0 ? new String[0] : null; }
    }
}
