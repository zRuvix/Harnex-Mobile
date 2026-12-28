package app.harnex.mobile.net;

import com.jcraft.jsch.XDH;
import java.math.BigInteger;
import java.security.SecureRandom;

/** The key exchange most servers prefer. Android has it only since version 13, so here it is for all. RFC 7748. */
public final class X25519 implements XDH {
    private static final BigInteger P = BigInteger.ONE.shiftLeft(255).subtract(BigInteger.valueOf(19));
    private static final BigInteger A24 = BigInteger.valueOf(121665);
    private byte[] mine;

    @Override public void init(String name, int size) {
        if (!"X25519".equals(name)) throw new UnsupportedOperationException(name);
        mine = new byte[32];
        new SecureRandom().nextBytes(mine);
    }
    @Override public byte[] getQ() {
        byte[] base = new byte[32];
        base[0] = 9;
        return times(mine, base);
    }
    @Override public byte[] getSecret(byte[] theirs) {
        byte[] secret = times(mine, theirs);
        int any = 0;
        for (byte b : secret) any |= b;
        if (any == 0) throw new IllegalStateException("The server sent a key that is not one");
        return secret;
    }
    @Override public boolean validate(byte[] theirs) { return theirs.length == 32; }

    static byte[] times(byte[] scalar, byte[] point) {
        byte[] k = scalar.clone();
        k[0] &= (byte) 248;
        k[31] = (byte) (k[31] & 127 | 64);
        byte[] u = point.clone();
        u[31] &= 127;
        BigInteger x1 = number(u).mod(P), x2 = BigInteger.ONE, z2 = BigInteger.ZERO, x3 = x1, z3 = BigInteger.ONE;
        int swap = 0;
        for (int t = 254; t >= 0; t--) {
            int bit = k[t >> 3] >> (t & 7) & 1;
            if ((swap ^ bit) == 1) { BigInteger x = x2; x2 = x3; x3 = x; BigInteger z = z2; z2 = z3; z3 = z; }
            swap = bit;
            BigInteger a = x2.add(z2), aa = a.multiply(a).mod(P), b = x2.subtract(z2), bb = b.multiply(b).mod(P), e = aa.subtract(bb);
            BigInteger da = x3.subtract(z3).multiply(a).mod(P), cb = x3.add(z3).multiply(b).mod(P), sum = da.add(cb), less = da.subtract(cb);
            x3 = sum.multiply(sum).mod(P);
            z3 = x1.multiply(less.multiply(less)).mod(P);
            x2 = aa.multiply(bb).mod(P);
            z2 = e.multiply(aa.add(A24.multiply(e))).mod(P);
        }
        if (swap == 1) { x2 = x3; z2 = z3; }
        byte[] big = x2.multiply(z2.modPow(P.subtract(BigInteger.valueOf(2)), P)).mod(P).toByteArray(), out = new byte[32];
        for (int i = 0; i < big.length && i < 32; i++) out[i] = big[big.length - 1 - i];
        return out;
    }
    private static BigInteger number(byte[] little) {
        byte[] big = new byte[little.length];
        for (int i = 0; i < big.length; i++) big[i] = little[little.length - 1 - i];
        return new BigInteger(1, big);
    }
}
