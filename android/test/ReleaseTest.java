package app.onescreen;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;

/** Runs on the build machine. */
final class ReleaseTest {
    private static final String ABC = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    public static void main(String[] args) throws IOException {
        check(Release.newer("0.7.0", "0.6.1"), "newer");
        check(Release.newer("0.10.0", "0.9.9"), "numbers, not letters");
        check(Release.newer("1.0", "0.9.9"), "a short version");
        check(!Release.newer("0.7.0", "0.7.0-3"), "a rebuild is the same version");
        check(!Release.newer("0.6.9", "0.7.0"), "older");
        check(!Release.newer("", "0.7.0") && !Release.newer("draft", "0.7.0"), "no version");

        String page = "https://github.com/yurushia/Hingeless/releases/download/v0.7.0/Hingeless.apk";
        check(Release.trusted(page, "sha256:" + ABC), "a release");
        check(!Release.trusted("https://example.com/Hingeless.apk", "sha256:" + ABC), "another address");
        check(!Release.trusted(page, "") && !Release.trusted(page, "sha256:"), "no hash");

        Release release = new Release("0.7.0", "", 3, page, ABC);
        File file = File.createTempFile("update", ".apk");
        Files.write(file.toPath(), "abc".getBytes(StandardCharsets.UTF_8));
        release.check(file);
        Files.write(file.toPath(), "abd".getBytes(StandardCharsets.UTF_8));
        try {
            release.check(file);
            throw new AssertionError("a damaged file");
        } catch (IOException expected) {
            file.delete();
        }
        System.out.println("Updates: all tests passed");
    }

    private static void check(boolean good, String what) {
        if (!good) {
            throw new AssertionError(what);
        }
    }
}
