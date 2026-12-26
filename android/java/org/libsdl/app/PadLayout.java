package org.libsdl.app;

import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;

import java.util.ArrayList;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/**
 * The numbers SDL gives a controller's inputs. It lives in SDL's package to share its axis order.
 * Must match SDL_sysjoystick.c and SDLControllerManager.pollInputDevices.
 */
public final class PadLayout {
    private PadLayout() {
    }

    /** SDL's button for a key, or -1. */
    public static int button(int key) {
        switch (key) {
            case KeyEvent.KEYCODE_BUTTON_A:
            case KeyEvent.KEYCODE_DPAD_CENTER:
                return 0;
            case KeyEvent.KEYCODE_BUTTON_B:
                return 1;
            case KeyEvent.KEYCODE_BUTTON_X:
                return 2;
            case KeyEvent.KEYCODE_BUTTON_Y:
                return 3;
            case KeyEvent.KEYCODE_BACK:
            case KeyEvent.KEYCODE_BUTTON_SELECT:
                return 4;
            case KeyEvent.KEYCODE_BUTTON_MODE:
                return 5;
            case KeyEvent.KEYCODE_MENU:
            case KeyEvent.KEYCODE_BUTTON_START:
                return 6;
            case KeyEvent.KEYCODE_BUTTON_THUMBL:
                return 7;
            case KeyEvent.KEYCODE_BUTTON_THUMBR:
                return 8;
            case KeyEvent.KEYCODE_BUTTON_L1:
                return 9;
            case KeyEvent.KEYCODE_BUTTON_R1:
                return 10;
            case KeyEvent.KEYCODE_DPAD_UP:
                return 11;
            case KeyEvent.KEYCODE_DPAD_DOWN:
                return 12;
            case KeyEvent.KEYCODE_DPAD_LEFT:
                return 13;
            case KeyEvent.KEYCODE_DPAD_RIGHT:
                return 14;
            case KeyEvent.KEYCODE_BUTTON_L2:
            case KeyEvent.KEYCODE_MEDIA_RECORD:
                return 15;
            case KeyEvent.KEYCODE_BUTTON_R2:
                return 16;
            case KeyEvent.KEYCODE_BUTTON_C:
                return 17;
            case KeyEvent.KEYCODE_BUTTON_Z:
                return 18;
            default:
                return key >= KeyEvent.KEYCODE_BUTTON_1 && key <= KeyEvent.KEYCODE_BUTTON_16
                        ? 20 + key - KeyEvent.KEYCODE_BUTTON_1 : -1;
        }
    }

    /** The sticks and triggers. An axis's place in the list is SDL's number for it. */
    public static List<InputDevice.MotionRange> axes(InputDevice device) {
        List<InputDevice.MotionRange> ranges = new ArrayList<>(device.getMotionRanges());
        Collections.sort(ranges, new SDLJoystickHandler.RangeComparator());
        List<InputDevice.MotionRange> axes = new ArrayList<>();
        Set<Integer> seen = new HashSet<>();
        for (InputDevice.MotionRange range : ranges) {
            int axis = range.getAxis();
            if ((range.getSource() & InputDevice.SOURCE_CLASS_JOYSTICK) != 0 && seen.add(axis)
                    && axis != MotionEvent.AXIS_HAT_X && axis != MotionEvent.AXIS_HAT_Y) {
                axes.add(range);
            }
        }
        return axes;
    }
}
