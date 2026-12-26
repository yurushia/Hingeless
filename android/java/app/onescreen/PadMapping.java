package app.onescreen;

import java.util.LinkedHashMap;
import java.util.Map;

/** What the controller setup asks for, and SDL's text form of the answers. */
final class PadMapping {
    /** A button may also be a trigger. A stick direction has to be a stick. */
    enum Input { BUTTON, STICK, TRIGGER }

    /**
     * One question. The game reads SDL's controls by position, so the field is
     * the control its default layout uses for that action.
     */
    enum Step {
        A("a", Input.BUTTON, "b0", "Press A", "Confirm"),
        B("b", Input.BUTTON, "b1", "Press B", "Back"),
        X("y", Input.BUTTON, "b3", "Press X", "Extra actions"),
        Y("x", Input.BUTTON, "b2", "Press Y", "Camp menu"),
        L("leftshoulder", Input.BUTTON, "b9", "Press L", "Left shoulder button"),
        R("rightshoulder", Input.BUTTON, "b10", "Press R", "Right shoulder button"),
        START("start", Input.BUTTON, "b6", "Press Start", "Start"),
        SELECT("back", Input.BUTTON, "b4", "Press Select", "Select"),
        UP("dpup", Input.BUTTON, "b11", "Press up on the D-pad", "Up"),
        DOWN("dpdown", Input.BUTTON, "b12", "Press down on the D-pad", "Down"),
        LEFT("dpleft", Input.BUTTON, "b13", "Press left on the D-pad", "Left"),
        RIGHT("dpright", Input.BUTTON, "b14", "Press right on the D-pad", "Right"),
        MOVE_X("leftx", Input.STICK, "a0", "Push the left stick right", "Move"),
        MOVE_Y("lefty", Input.STICK, "a1", "Pull the left stick down", "Move"),
        LOOK_X("rightx", Input.STICK, "a2", "Push the right stick right", "Turn the camera"),
        LOOK_Y("righty", Input.STICK, "a3", "Pull the right stick down", "Turn the camera"),
        TOUCH("lefttrigger", Input.TRIGGER, "a4", "Press the left trigger", "Hold to see the touch screen"),
        HELP("righttrigger", Input.TRIGGER, "a5", "Press the right trigger", "Hold to see the controls"),
        MAPPER("rightstick", Input.BUTTON, "b8", "Click the right stick", "Map");

        final String field;
        final Input input;
        final String standard;
        final String prompt;
        final String action;

        Step(String field, Input input, String standard, String prompt, String action) {
            this.field = field;
            this.input = input;
            this.standard = standard;
            this.prompt = prompt;
            this.action = action;
        }
    }

    private final Map<Step, String> answers = new LinkedHashMap<>();

    /** The input alone: "+a4" and "a4~" are both axis a4. */
    private static String source(String input) {
        return input.replaceAll("[^ab0-9]", "");
    }

    /** The step that already uses an input, or null. */
    Step owner(String input) {
        for (Map.Entry<Step, String> answer : answers.entrySet()) {
            if (source(answer.getValue()).equals(source(input))) {
                return answer.getKey();
            }
        }
        return null;
    }

    void set(Step step, String input) {
        answers.put(step, input);
    }

    boolean isEmpty() {
        return answers.isEmpty();
    }

    /** Skipped steps keep their usual input, unless another step took it. */
    @Override
    public String toString() {
        StringBuilder text = new StringBuilder();
        for (Step step : Step.values()) {
            String input = answers.get(step);
            if (input == null && owner(step.standard) == null) {
                input = step.standard;
            }
            if (input != null) {
                text.append(step.field).append(':').append(input).append(',');
            }
        }
        return text.toString();
    }
}
