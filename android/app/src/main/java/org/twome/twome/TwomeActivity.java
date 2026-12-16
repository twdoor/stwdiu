package org.twome.twome;

import android.os.Build;
import android.os.Bundle;
import android.view.View;
import android.view.WindowInsets;

import dev.gpui.mobile.GpuiInputActivity;

public final class TwomeActivity extends GpuiInputActivity {
    private final VaultDocuments vault = new VaultDocuments();

    // Let GPUI handle Back as a key first. At the library root, background
    // the task so a return can resume the same native event loop.
    @SuppressWarnings("deprecation")
    @Override public void onBackPressed() {
        moveTaskToBack(true);
    }

    // Called on a GPUI worker, including when a provider needs network access.
    public String vaultRequest(String request) {
        return vault.handle(getContentResolver(), request);
    }

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        // Android 15+ draws edge to edge. Shrink NativeActivity's content rect
        // for the keyboard so gpui-mobile reports the new safe area to GPUI.
        if (Build.VERSION.SDK_INT >= 35) {
            View content = findViewById(android.R.id.content);
            content.setOnApplyWindowInsetsListener((view, insets) -> {
                int bottom = insets.getInsets(WindowInsets.Type.ime()).bottom;
                view.setPadding(0, 0, 0, bottom);
                return insets;
            });
        }
    }
}
