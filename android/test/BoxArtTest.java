package app.onescreen;

import java.io.IOException;
import java.util.Arrays;
import java.util.List;

/** Runs on the build machine. */
final class BoxArtTest {
    public static void main(String[] args) throws IOException {
        List<String> names = Arrays.asList("Fire Emblem - Awakening (Europe) (En,Fr,De,Es,It)", "Fire Emblem - Awakening (USA)",
                "Fire Emblem Echoes - Shadows of Valentia (USA) (En,Fr,Es)", "Fire Emblem Fates - Birthright (USA)",
                "Fire Emblem Fates - Special Edition (USA)", "Fire Emblem Warriors (USA)", "Shin Megami Tensei IV (Japan)", "Shin Megami Tensei IV (USA)",
                "Shin Megami Tensei IV - Apocalypse (USA)", "Pokemon X (USA)");
        // The file's own name knows the edition, the game's name helps when the file was renamed.
        first(names, "Fire Emblem Fates - Special Edition (USA)", "Fire Emblem Fates - Special Edition (USA)", "Fire Emblem Fates");
        first(names, "Fire Emblem - Awakening (USA)", "Fire Emblem - Awakening (USA)", "Fire Emblem Awakening");
        first(names, "Fire Emblem - Awakening (USA)", "game", "Fire Emblem Awakening");
        first(names, "Shin Megami Tensei IV (USA)", "smt4", "Shin Megami Tensei IV");
        first(names, "Fire Emblem Echoes - Shadows of Valentia (USA) (En,Fr,Es)", "echoes", "FIRE EMBLEM ECHOES: Shadows of Valentia");
        check(BoxArt.alike("Shin Megami Tensei IV (USA)", "Shin Megami Tensei IV") >= BoxArt.SURE, "sure of the same game");
        check(BoxArt.alike("Fire Emblem Warriors (USA)", "Mario Kart 7 (USA)") < BoxArt.SURE, "not sure of another one");
        check(BoxArt.rank(names, "Zelda").isEmpty(), "nothing in common");
        check(BoxArt.encode("A & B (USA).png").equals("A%20%26%20B%20%28USA%29.png"), "address");
        System.out.println("Box art: all tests passed");
    }

    private static void first(List<String> names, String expected, String... wanted) {
        String found = BoxArt.rank(names, wanted).get(0);
        check(found.equals(expected), expected + ", not " + found);
    }

    private static void check(boolean good, String what) {
        if (!good) {
            throw new AssertionError(what);
        }
    }
}
