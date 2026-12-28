package app.harnex.mobile.net;

/** Something went wrong, in words for the person. */
public class Trouble extends Exception {
    /** Trying again would not help. */
    public final boolean ends;
    /** The right server answered, and it was the one that said no. */
    boolean sure;
    public Trouble(String words) { this(words, false); }
    public Trouble(String words, boolean ends) { super(words); this.ends = ends; }
}
