package dev.droidnest.counter;

import android.app.Activity;
import android.os.Bundle;
import android.view.View;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

public final class MainActivity extends Activity {
    static {
        System.loadLibrary("counter");
    }

    private static native int adjust(int initial);
    private static native int adjust(int value, int delta);
    private int count;
    private TextView display;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        LinearLayout content = new LinearLayout(this);
        content.setOrientation(LinearLayout.VERTICAL);
        TextView title = new TextView(this);
        title.setText("JNI counter");
        content.addView(title);
        count = adjust(4);
        display = new TextView(this);
        display.setText(Integer.toString(count));
        content.addView(display);
        LinearLayout controls = new LinearLayout(this);
        controls.setOrientation(LinearLayout.HORIZONTAL);
        controls.addView(stepButton("-7", -7));
        controls.addView(stepButton("+7", 7));
        content.addView(controls);
        setContentView(content);
    }

    private Button stepButton(String label, int step) {
        Button button = new Button(this);
        button.setText(label);
        button.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View view) {
                count = adjust(count, step);
                display.setText(Integer.toString(count));
            }
        });
        return button;
    }
}
