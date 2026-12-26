package org.libsdl.app;

import android.view.InputDevice;

import java.util.List;

/** SDL misses what happens while an Android menu has the focus, such as letting a button go. */
public final class PadRelease {
    private PadRelease() {
    }

    /** Put every controller at rest. The next input brings back what is still held. */
    public static void all(Iterable<Integer> keys) {
        for (int id : InputDevice.getDeviceIds()) {
            if (!SDLControllerManager.isDeviceSDLJoystick(id)) {
                continue;
            }
            for (int key : keys) {
                SDLControllerManager.onNativePadUp(id, key, 0);
            }
            List<InputDevice.MotionRange> axes = PadLayout.axes(InputDevice.getDevice(id));
            for (int i = 0; i < axes.size(); i++) {
                // SDL stretches a trigger to -1...1, so -1 is its rest.
                SDLControllerManager.onNativeJoy(id, i, axes.get(i).getMin() < 0 ? 0 : -1);
            }
            SDLControllerManager.onNativeHat(id, 0, 0, 0);
        }
    }
}
