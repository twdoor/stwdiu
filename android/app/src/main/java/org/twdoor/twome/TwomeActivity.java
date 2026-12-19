package org.twdoor.twome;

import android.content.res.Configuration;
import android.hardware.input.InputManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.view.InputDevice;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;

import dev.gpui.mobile.GpuiInputActivity;
import dev.gpui.mobile.GpuiPickerActivity;

public final class TwomeActivity extends GpuiInputActivity {
    private final VaultDocuments vault = new VaultDocuments();
    private volatile boolean hardwareKeyboard;
    private InputManager inputManager;
    private final InputManager.InputDeviceListener inputDeviceListener =
            new InputManager.InputDeviceListener() {
                @Override public void onInputDeviceAdded(int deviceId) {
                    refreshHardwareKeyboard(getResources().getConfiguration());
                }

                @Override public void onInputDeviceRemoved(int deviceId) {
                    refreshHardwareKeyboard(getResources().getConfiguration());
                }

                @Override public void onInputDeviceChanged(int deviceId) {
                    refreshHardwareKeyboard(getResources().getConfiguration());
                }
            };

    private static native void nativeHardwareKeyboard(boolean connected);

    private boolean detectHardwareKeyboard(Configuration config) {
        if (config != null
                && config.hardKeyboardHidden == Configuration.HARDKEYBOARDHIDDEN_YES) {
            return false;
        }
        InputManager im = inputManager != null
                ? inputManager
                : (InputManager) getSystemService(INPUT_SERVICE);
        if (im != null) {
            for (int id : im.getInputDeviceIds()) {
                InputDevice device = im.getInputDevice(id);
                if (device == null || device.isVirtual()) continue;
                if (Build.VERSION.SDK_INT >= 27 && !device.isEnabled()) continue;
                int sources = device.getSources();
                if ((sources & InputDevice.SOURCE_KEYBOARD) == InputDevice.SOURCE_KEYBOARD
                        && device.getKeyboardType() == InputDevice.KEYBOARD_TYPE_ALPHABETIC) {
                    return true;
                }
            }
            return false;
        }
        return config != null
                && config.keyboard != Configuration.KEYBOARD_NOKEYS
                && config.hardKeyboardHidden == Configuration.HARDKEYBOARDHIDDEN_NO;
    }

    private boolean hardwareOnly() {
        // Respect Android's "Show on-screen keyboard" option for physical keyboards.
        return Settings.Secure.getInt(getContentResolver(), "show_ime_with_hard_keyboard", 0) == 0;
    }

    private void refreshHardwareKeyboard(Configuration config) {
        boolean connected = detectHardwareKeyboard(config);
        hardwareKeyboard = connected;
        if (connected && hardwareOnly()) {
            gpuiHideKeyboard(0);
        }
        try {
            nativeHardwareKeyboard(connected);
        } catch (UnsatisfiedLinkError ignored) {
            // Rust also queries hasHardwareKeyboard() during startup.
        }
    }

    public boolean hasHardwareKeyboard() {
        boolean connected = detectHardwareKeyboard(getResources().getConfiguration());
        hardwareKeyboard = connected;
        return connected;
    }

    @Override public void gpuiShowKeyboard(int keyboardType, long session) {
        if (hasHardwareKeyboard() && hardwareOnly()) {
            gpuiHideKeyboard(session);
            return;
        }
        super.gpuiShowKeyboard(keyboardType, session);
    }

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

    // Called on a GPUI worker to check, download, verify, and prompt Android APK updates.
    public String updateRequest(String request) {
        return AppUpdater.handle(this, request);
    }

    // Recovers a folder pick if Android killed the process while the system picker was open.
    public String takePendingTreePick() {
        String[] pending = GpuiPickerActivity.getPendingResult(this);
        if (pending == null || pending.length == 0) return null;
        String uri = pending[0];
        return uri != null && uri.contains("/tree/") ? uri : null;
    }

    // Keep Android's status and navigation bars in sync with Stwdiu's active light/dark theme.
    @SuppressWarnings("deprecation")
    public void setSystemBars(boolean lightBars, int argb) {
        runOnUiThread(() -> {
            Window window = getWindow();
            if (window == null) return;
            View decor = window.getDecorView();
            decor.setBackgroundColor(argb);
            if (Build.VERSION.SDK_INT < 35) {
                window.setStatusBarColor(argb);
                window.setNavigationBarColor(argb);
            }
            if (Build.VERSION.SDK_INT >= 30) {
                WindowInsetsController controller = window.getInsetsController();
                if (controller != null) {
                    int mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                            | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
                    controller.setSystemBarsAppearance(lightBars ? mask : 0, mask);
                }
            } else {
                int flags = decor.getSystemUiVisibility();
                int mask = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR
                        | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
                decor.setSystemUiVisibility(lightBars ? (flags | mask) : (flags & ~mask));
            }
        });
    }

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        inputManager = (InputManager) getSystemService(INPUT_SERVICE);
        if (inputManager != null) {
            inputManager.registerInputDeviceListener(
                    inputDeviceListener, new Handler(Looper.getMainLooper()));
        }
        refreshHardwareKeyboard(getResources().getConfiguration());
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

    @Override protected void onResume() {
        super.onResume();
        refreshHardwareKeyboard(getResources().getConfiguration());
    }

    @Override public void onConfigurationChanged(Configuration newConfig) {
        super.onConfigurationChanged(newConfig);
        refreshHardwareKeyboard(newConfig);
    }

    @Override protected void onDestroy() {
        if (inputManager != null) {
            inputManager.unregisterInputDeviceListener(inputDeviceListener);
            inputManager = null;
        }
        super.onDestroy();
    }
}
