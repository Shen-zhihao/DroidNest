package dev.droidnest.strings;

import android.app.Activity;
import android.os.Bundle;
import android.view.View;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

public final class MainActivity extends Activity {
    static {
        System.loadLibrary("strings");
    }

    private static native String title();
    private static native String local(String value);
    private static native String copy(String value);
    private static native String prefix(String value, int count);
    private static native int units(String value);
    private static native int bytes(String value);

    private TextView message;
    private TextView length;
    private TextView encoded;
    private boolean expanded;

    private void show(String value) {
        String alias = local(value);
        String result = copy(alias);
        if (alias != value || result == value || !result.equals(value)) {
            message.setText("Unexpected string identity");
            return;
        }
        message.setText(result);
        length.setText(Integer.toString(units(result)));
        encoded.setText(Integer.toString(bytes(result)));
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        LinearLayout content = new LinearLayout(this);
        content.setOrientation(LinearLayout.VERTICAL);
        TextView heading = new TextView(this);
        heading.setText(title());
        content.addView(heading);
        message = new TextView(this);
        content.addView(message);
        length = new TextView(this);
        encoded = new TextView(this);
        LinearLayout sizes = new LinearLayout(this);
        sizes.setOrientation(LinearLayout.HORIZONTAL);
        TextView unitsLabel = new TextView(this);
        unitsLabel.setText("UTF-16");
        sizes.addView(unitsLabel);
        sizes.addView(length);
        TextView bytesLabel = new TextView(this);
        bytesLabel.setText("MUTF-8");
        sizes.addView(bytesLabel);
        sizes.addView(encoded);
        content.addView(sizes);
        String text = "你好 🌱 DroidNest";
        show(local(null) == null ? prefix(text, 5) : "Unexpected reference");
        Button button = new Button(this);
        button.setText("Show more");
        button.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View view) {
                expanded = !expanded;
                show(expanded ? text : prefix(text, 5));
                ((Button) view).setText(expanded ? "Show less" : "Show more");
            }
        });
        content.addView(button);
        setContentView(content);
    }
}
