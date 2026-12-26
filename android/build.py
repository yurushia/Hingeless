#!/usr/bin/env python3
"""Build the Android APK, without Gradle.

Needs Rust with the aarch64-linux-android target, a JDK 17 or newer, the Android NDK, and an Android SDK with
platforms;android-36 and build-tools;36.0.0. They are found through CARGO, JAVA_HOME, ANDROID_NDK_HOME and
ANDROID_HOME, which android-tools/env.sh sets.

    python android/build.py [--revision N] [--new-key]      the APK is dist/Hingeless.apk

--new-key is for the first build on a computer that has no signing key.
"""
import argparse
import os
import re
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
OUT = ROOT / "target" / "android"
API = 30  # MainActivity needs All files access.
SDK_TARGET = 34
TARGET = "aarch64-linux-android"
# 64-bit devices with 16 KB pages refuse to load anything aligned to less.
PAGES = "-Wl,-z,max-page-size=16384"


def run(*command, **kwargs):
    print("+", " ".join(Path(str(c)).name for c in command[:3]), "...", flush=True)
    if subprocess.run([str(c) for c in command], **kwargs).returncode:
        sys.exit(f"{Path(str(command[0])).name} failed")


def tool_env():
    """The SDK's scripts look for java on the PATH, and must not find our folder of that name."""
    return dict(os.environ, PATH=f"{home('JAVA_HOME') / 'bin'}{os.pathsep}{os.environ['PATH']}")


def home(name):
    return Path(os.environ.get(name) or sys.exit(f"Set {name}. See the top of {__file__}."))


def adrenotools(clang, build):
    """libadrenotools and its hooks, as its CMakeLists.txt files build them."""
    source = HERE / "third_party/libadrenotools"
    bypass, hook = source / "lib/linkernsbypass", source / "src/hook"
    build.mkdir(parents=True, exist_ok=True)
    cxx = Path(f"{clang}++")
    flags = ["-O2", "-fPIC", "-shared", "-w", "-I", source / "include", "-I", source, "-I", bypass, PAGES, "-Wl,-s"]
    shared = sorted(bypass.glob("*.cpp"))
    hidden = ["-fvisibility=hidden"]

    def link(name, compiler, sources, *more):
        run(compiler, *flags, *more, *sources, "-o", build / f"lib{name}.so", f"-Wl,-soname,lib{name}.so", "-landroid", "-ldl", "-llog")

    link("adrenotools", cxx, [source / "src/bcenabler.cpp", source / "src/driver.cpp", *shared], "-static-libstdc++")
    link("hook_impl", cxx, [hook / "hook_impl.cpp", *shared], "-static-libstdc++", *hidden)
    for name in ("main_hook", "file_redirect_hook", "gsl_alloc_hook"):
        link(name, clang, [hook / f"{name}.c"], *hidden, "-Wl,-z,global", f"-L{build}", "-lhook_impl")
    return sorted(build.glob("*.so"))


def native(ndk):
    """Every shared library that goes into lib/arm64-v8a."""
    tools = next((ndk / "toolchains/llvm/prebuilt").iterdir()) / "bin"
    clang = tools / f"{TARGET}{API}-clang"
    key = TARGET.replace("-", "_")
    env = dict(os.environ)
    env.update({
        f"CARGO_TARGET_{key.upper()}_LINKER": str(clang), f"CC_{key}": str(clang), f"AR_{key}": str(tools / "llvm-ar"),
        # Keep this computer's paths out of the APK.
        f"CARGO_ENCODED_RUSTFLAGS": "\x1f".join([f"--remap-path-prefix={ROOT}=/hingeless", f"--remap-path-prefix={Path.home()}=/build", f"-Clink-arg={PAGES}"]),
        "CARGO_TARGET_DIR": str(ROOT / "target"),
    })
    run(os.environ.get("CARGO", "cargo"), "build", "--locked", "--release", "--target", TARGET, "-p", "hingeless-android", cwd=ROOT, env=env)
    staged = OUT / "lib"
    shutil.rmtree(staged, ignore_errors=True)
    staged.mkdir(parents=True)
    # The unstripped copy stays in target/ for making sense of crashes.
    for library in [ROOT / "target" / TARGET / "release/libhingeless.so", *adrenotools(clang, OUT / "adrenotools")]:
        run(tools / "llvm-strip", "--strip-unneeded", library, "-o", staged / library.name)
    return staged


def resources(args, tools, platform):
    """Link the manifest and res into an APK without code, plus R.java."""
    version = re.search(r'^version = "([0-9.]+)"', (HERE / "native/Cargo.toml").read_text(), re.M)[1]
    major, minor, patch = (int(n) for n in version.split("."))
    compiled, base = OUT / "resources.zip", OUT / "base.apk"
    run(tools / "aapt2", "compile", "--dir", HERE / "res", "-o", compiled)
    run(tools / "aapt2", "link", "-o", base, "-I", platform, "--manifest", HERE / "AndroidManifest.xml", "--java", OUT / "r",
        "--min-sdk-version", API, "--target-sdk-version", SDK_TARGET,
        # test builds called 0.9.0 were handed out before 0.7.1, and Android only goes up
        "--version-code", (major * 10000 + minor * 100 + patch + 200) * 100 + args.revision, "--version-name", f"{version}-{args.revision}", compiled)
    return base


def java(tools, platform):
    """Compile the launcher into classes.dex."""
    jdk = home("JAVA_HOME") / "bin"
    work = OUT / "java"
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)
    sources = [*sorted((HERE / "java").rglob("*.java")), *sorted((OUT / "r").rglob("*.java"))]
    run(jdk / "javac", "-nowarn", "-Xlint:-options", "-encoding", "UTF-8", "-source", "11", "-target", "11", "-classpath", platform, "-d", work / "classes", *sources)
    # The code that moves saves and edits settings needs no device to run.
    classpath = os.pathsep.join(str(p) for p in (work / "classes", platform))
    run(jdk / "javac", "-encoding", "UTF-8", "-classpath", classpath, "-d", work / "test", *sorted((HERE / "test").glob("*.java")))
    for test in ("BoxArtTest", "FilesTest", "ReleaseTest", "SettingsTest", "SensorsTest"):
        run(jdk / "java", "-classpath", os.pathsep.join((str(work / "test"), classpath)), f"app.onescreen.{test}")
    jar = work / "classes.jar"
    with zipfile.ZipFile(jar, "w") as out:
        for path in sorted((work / "classes").rglob("*.class")):
            out.write(path, path.relative_to(work / "classes").as_posix())
    run(tools / "d8", "--release", "--min-api", API, "--lib", platform, "--output", work, jar, cwd=work, env=tool_env())
    return work / "classes.dex"


def signing():
    return Path(os.environ.get("HINGELESS_KEYSTORE", HERE / "signing.keystore")), os.environ.get("HINGELESS_KEYSTORE_PASSWORD", "android")


def package(tools, base, staged, dex):
    third = HERE / "third_party/libadrenotools"
    notices = {path.name: path for path in (HERE / "licenses").iterdir()}
    notices["LICENSE-libadrenotools.txt"] = third / "LICENSE"
    notices["LICENSE-linkernsbypass.txt"] = third / "lib/linkernsbypass/LICENSE"
    with zipfile.ZipFile(base, "a", zipfile.ZIP_DEFLATED) as apk:
        apk.write(dex, "classes.dex")
        for library in sorted(staged.iterdir()):
            apk.write(library, f"lib/arm64-v8a/{library.name}")
        for name, path in sorted(notices.items()):
            apk.write(path, f"assets/licenses/{name}")
    aligned = OUT / "aligned.apk"
    run(tools / "zipalign", "-f", "-p", "4", base, aligned)
    # Updates only install over an APK signed with the same key. Keep this file.
    key, password = signing()
    if not key.is_file():
        run(home("JAVA_HOME") / "bin/keytool", "-genkeypair", "-keystore", key, "-storepass", password, "-keypass", password,
            "-alias", "hingeless", "-keyalg", "RSA", "-keysize", "2048", "-validity", "10000", "-dname", "CN=Hingeless")
    apk = ROOT / "dist/Hingeless.apk"
    apk.parent.mkdir(exist_ok=True)
    run(tools / "apksigner", "sign", "--ks", key, "--ks-pass", "env:HINGELESS_KEYSTORE_PASSWORD", "--v4-signing-enabled", "false",
        "--out", apk, aligned, cwd=OUT, env=dict(tool_env(), HINGELESS_KEYSTORE_PASSWORD=password))
    run(tools / "apksigner", "verify", apk, cwd=OUT, env=tool_env())
    return apk


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--revision", type=int, default=1, help="raise it for each APK you give out")
    parser.add_argument("--new-key", action="store_true", help="make a signing key when there is none. Its APKs do not install over other people's")
    args = parser.parse_args()
    key, _ = signing()
    if not key.is_file() and not args.new_key:
        sys.exit(f"There is no signing key at {key}. Without the one from before, players cannot update.\n"
                 "Put its copy back, or add --new-key if this is your own build.")
    OUT.mkdir(parents=True, exist_ok=True)
    sdk = home("ANDROID_HOME")
    platform, tools = sdk / "platforms/android-36/android.jar", sdk / "build-tools/36.0.0"
    base = resources(args, tools, platform)
    dex = java(tools, platform)
    print(package(tools, base, native(home("ANDROID_NDK_HOME")), dex))


if __name__ == "__main__":
    main()
