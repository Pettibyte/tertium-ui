# Tertium devcontainer

The image uses Ubuntu 26.04 on `linux/amd64`. It includes Rust, WASM tooling, Node, Playwright, JDK 17, Gradle, and the Android SDK and NDK. It also includes Python and `jsonschema` for the offline schema check. On arm64 hosts, Docker requires x86-64 emulation for this image.

## Build and start

Review the [Android SDK license](https://developer.android.com/studio/terms) before you build. The image build accepts the licenses to install Android packages.

To check an image build without using the layer cache, run:

```sh
devcontainer build --workspace-folder . --no-cache --no-lockfile
```

The emulator requires `/dev/kvm` on the Linux Docker host. The container passes through this device and adds its group ID. The default group ID is `991`. If your Docker host uses a different group ID, export `ANDROID_KVM_GID` before you start the Dev Containers client or CLI. On the Docker host, get the group ID with `stat -c '%g' /dev/kvm`.

If the Docker host does not have KVM, remove `--device` and `--group-add` from your local `devcontainer.json`. Android builds do not require KVM. You can test an APK on a physical device.

To start the container, select **Reopen in Container** in a Dev Containers client or run:

```sh
devcontainer up --workspace-folder .
```

If you change the launch arguments, recreate the container. For Web preview, bind the development server to `0.0.0.0:3000`. The container forwards port `3000`. This repository does not yet contain a preview server.

## Android emulator

Inside the container, check KVM access with `emulator -accel-check`. Create an Android virtual device once per container:

```sh
printf 'no\n' | avdmanager create avd --name tertium-api35 --package 'system-images;android-35;google_apis;x86_64'
emulator @tertium-api35 -no-window -no-audio -gpu swiftshader -accel on
```

In another terminal, wait for `adb -e shell getprop sys.boot_completed` to return `1`. Stop the emulator with `adb -e emu kill`.

## iOS builds

Use Xcode on a Mac or a macOS CI runner for supported iOS builds and signing. Keep signing credentials out of the image and repository.

The image keeps Swift, xtool, and the Rust iOS targets for experiments on Linux. It does not include an Apple SDK, Xcode archive, or signing assets. Linux is not a supported iOS build or signing path.
