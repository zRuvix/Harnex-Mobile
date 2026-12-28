package app.harnex.mobile.net;

import com.jcraft.jsch.Identity;
import java.math.BigInteger;
import java.security.PrivateKey;
import java.security.Signature;
import java.security.interfaces.ECPublicKey;
import java.util.Base64;

/** The keys the phone shows to the server. */
public final class Keys {
    private Keys() {}

    /** The one that stays. The private half can be in hardware, where nobody gets it out. */
    public static Identity lasting(PrivateKey key, ECPublicKey open) {
        byte[] blob = blobOf(open);
        return new Shown("ecdsa-sha2-nistp256", blob) {
            @Override byte[] sign(byte[] data) throws Exception {
                Signature signature = Signature.getInstance("SHA256withECDSA");
                signature.initSign(key);
                signature.update(data);
                byte[] der = signature.sign();
                // Two numbers, each with a tag and a length in front.
                int at = der[1] < 0 ? 3 : 2;
                int first = der[at + 1];
                BigInteger r = new BigInteger(1, java.util.Arrays.copyOfRange(der, at + 2, at + 2 + first));
                at += 2 + first;
                BigInteger s = new BigInteger(1, java.util.Arrays.copyOfRange(der, at + 2, at + 2 + der[at + 1]));
                return Blob.of(r, s);
            }
        };
    }

    /** The one from the code, for a few minutes. */
    static Identity passing(byte[] seed) {
        return new Shown("ssh-ed25519", Blob.of("ssh-ed25519", Ed25519.publicOf(seed))) {
            @Override byte[] sign(byte[] data) throws Exception { return Ed25519.sign(seed, data); }
        };
    }

    static byte[] blobOf(ECPublicKey open) {
        byte[] point = new byte[65];
        point[0] = 4;
        put(open.getW().getAffineX(), point, 1);
        put(open.getW().getAffineY(), point, 33);
        return Blob.of("ecdsa-sha2-nistp256", "nistp256", point);
    }
    /** As it stands in `authorized_keys`. */
    public static String line(ECPublicKey open) { return "ecdsa-sha2-nistp256 " + Base64.getEncoder().encodeToString(blobOf(open)); }

    private static void put(BigInteger number, byte[] into, int at) {
        byte[] bytes = number.toByteArray();
        int skip = Math.max(0, bytes.length - 32), size = bytes.length - skip;
        System.arraycopy(bytes, skip, into, at + 32 - size, size);
    }

    private abstract static class Shown implements Identity {
        private final String kind;
        private final byte[] blob;
        Shown(String kind, byte[] blob) { this.kind = kind; this.blob = blob; }
        abstract byte[] sign(byte[] data) throws Exception;
        @Override public boolean setPassphrase(byte[] words) { return true; }
        @Override public byte[] getPublicKeyBlob() { return blob; }
        @Override public byte[] getSignature(byte[] data) {
            try { return Blob.of(kind, sign(data)); } catch (Exception why) { throw new IllegalStateException("The key of this phone cannot be used: " + why.getMessage(), why); }
        }
        @Override public byte[] getSignature(byte[] data, String how) { return getSignature(data); }
        @Override public String getAlgName() { return kind; }
        @Override public String getName() { return "harnex"; }
        @Override public boolean isEncrypted() { return false; }
        @Override public void clear() {}
    }
}
