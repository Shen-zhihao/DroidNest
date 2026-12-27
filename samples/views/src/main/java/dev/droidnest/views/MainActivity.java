package dev.droidnest.views;

import android.app.Activity;
import android.content.SharedPreferences;
import android.os.Bundle;
import android.view.View;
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
        String packageName = prefs.getString("package", "Missing package");
        title.setText(packageName);
        content.addView(title);
        Button button = new Button(this);
        button.setText(ready ? "Continue" : "Missing context");
        if (ready) {
            button.setOnClickListener(new View.OnClickListener() {
                private boolean continued;

                @Override
                public void onClick(View view) {
                    continued = !continued;
                    title.setText(continued ? "Ready" : packageName);
                    ((Button) view).setText(continued ? "Back" : "Continue");
                }
            });
        }
        content.addView(button);
        setContentView(content);
    }
}
