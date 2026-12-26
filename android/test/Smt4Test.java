package app.onescreen;

import java.util.Arrays;

/** The controller setup in SDL's words. */
public final class Smt4Test {
    public static void main(String[] args) {
        // A swapped with B, the bottom screen on the right trigger, and up on the hat.
        String setup = Smt4.mapping("1:k97,2:k96,4096:+a22,64:-a16", false, Arrays.asList(0, 1, 11, 14, 23, 22), Arrays.asList(true, true, true, true, false, false));
        check(setup, "a:b1,");
        check(setup, "b:b0,");
        check(setup, "lefttrigger:a5,");
        check(setup, "dpup:b11,");
        check(setup, "start:b6,");
        if (setup.contains("righttrigger")) {
            throw new AssertionError("One trigger does two things: " + setup);
        }
        check(Smt4.mapping("", true, Arrays.asList(), Arrays.asList()), "a:b1,b:b0,y:b2,x:b3,");
    }

    private static void check(String setup, String part) {
        if (!setup.contains(part)) {
            throw new AssertionError(part + " is not in " + setup);
        }
    }
}
