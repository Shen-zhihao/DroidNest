package dev.droidnest.views;

import android.app.Activity;
import android.content.SharedPreferences;
import android.os.Bundle;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

public final class MainActivity extends Activity {
    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        SharedPreferences prefs = getBaseContext().getSharedPreferences("startup", MODE_PRIVATE);
        boolean ready = getApplicationContext() == getApplication()
            && getBaseContext() != getApplication().getBaseContext()
            && prefs.getBoolean("ready", false);

        LinearLayout content = new LinearLayout(this);
        content.setOrientation(LinearLayout.VERTICAL);
        TextView title = new TextView(this);
        title.setText(prefs.getString("package", "Missing package"));
        content.addView(title);
        Button button = new Button(this);
        button.setText(ready ? "Continue" : "Missing context");
        content.addView(button);
        setContentView(content);
    }
}
