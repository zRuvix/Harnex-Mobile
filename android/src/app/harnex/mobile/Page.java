package app.harnex.mobile;

import android.annotation.SuppressLint;
import android.content.Context;
import android.text.InputType;
import android.view.KeyEvent;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import android.webkit.WebView;

/**
 * The view that shows the app's pages. In the terminal its keyboard gives plain letters: phone
 * keyboards like to guess and correct words, which is no good for commands.
 */
@SuppressLint("ViewConstructor")
final class Page extends WebView {
    interface Keys { void typed(String text); }
    private final Keys keys;
    private boolean raw;
    Page(Context context, Keys keys) { super(context); this.keys = keys; }

    void raw(boolean raw) {
        if (this.raw == raw) return;
        this.raw = raw;
        getContext().getSystemService(InputMethodManager.class).restartInput(this);
    }

    @Override public InputConnection onCreateInputConnection(EditorInfo info) {
        InputConnection usual = super.onCreateInputConnection(info);
        if (!raw || usual == null) return usual;
        info.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
        info.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_FLAG_NO_EXTRACT_UI | EditorInfo.IME_ACTION_NONE | EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING;
        info.initialSelStart = info.initialSelEnd = 0;
        return new Letters();
    }

    /** Sends what is typed right away. A keyboard that still composes words is followed letter by letter. */
    final class Letters extends BaseInputConnection {
        private String word = "";
        Letters() { super(Page.this, false); }
        private void become(String next) {
            int same = 0;
            while (same < word.length() && same < next.length() && word.charAt(same) == next.charAt(same)) same++;
            StringBuilder out = new StringBuilder();
            for (int i = word.codePointCount(same, word.length()); i > 0; i--) out.append('\u007f');
            out.append(next, same, next.length());
            if (out.length() > 0) keys.typed(out.toString().replace('\n', '\r'));
            word = next;
        }
        @Override public boolean setComposingText(CharSequence text, int at) { become(text.toString()); return true; }
        @Override public boolean finishComposingText() { word = ""; return true; }
        @Override public boolean commitText(CharSequence text, int at) { become(text.toString()); word = ""; return true; }
        @Override public boolean deleteSurroundingText(int before, int after) { StringBuilder out = new StringBuilder(); for (int i = 0; i < before; i++) out.append('\u007f'); if (before > 0) keys.typed(out.toString()); return true; }
        @Override public boolean performEditorAction(int action) { keys.typed("\r"); return true; }
        @Override public CharSequence getTextBeforeCursor(int count, int flags) { return ""; }
        @Override public CharSequence getTextAfterCursor(int count, int flags) { return ""; }
        @Override public boolean sendKeyEvent(KeyEvent event) {
            String text = event.getKeyCode() == KeyEvent.KEYCODE_DEL ? "\u007f" : event.getKeyCode() == KeyEvent.KEYCODE_ENTER ? "\r" : event.getKeyCode() == KeyEvent.KEYCODE_TAB ? "\t" : event.getUnicodeChar() > 0 ? new String(Character.toChars(event.getUnicodeChar())) : null;
            if (text == null) return super.sendKeyEvent(event);
            if (event.getAction() == KeyEvent.ACTION_DOWN) { word = ""; keys.typed(text); }
            return true;
        }
    }
}
