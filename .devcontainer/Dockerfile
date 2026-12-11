FROM ubuntu:26.04

SHELL ["/bin/bash", "-o", "pipefail", "-c"]

ARG JDK_VERSION=17
ARG NODE_VERSION=22.23.5
ARG PLAYWRIGHT_VERSION=1.65.1
ARG ANDROID_CMDLINE_TOOLS_BUILD=13114758
ARG ANDROID_API=35
ARG ANDROID_BUILD_TOOLS=35.0.0
ARG ANDROID_NDK_VERSION=28.2.13676358
ARG GRADLE_VERSION=8.13
ARG SWIFT_VERSION=6.4.3
ARG XTOOL_VERSION=1.24.0
ARG RUST_VERSION=1.100.0
ARG WASM_PACK_VERSION=0.15.1
ARG CARGO_NDK_VERSION=4.1.2

ENV JAVA_HOME=/usr/lib/jvm/java-${JDK_VERSION}-openjdk-amd64 \
    ANDROID_HOME=/opt/android-sdk \
    PLAYWRIGHT_BROWSERS_PATH=/opt/playwright \
    APPIMAGE_EXTRACT_AND_RUN=1
ENV ANDROID_NDK_HOME=${ANDROID_HOME}/ndk/${ANDROID_NDK_VERSION}
ENV PATH=/home/ubuntu/.cargo/bin:/opt/swift/usr/bin:/opt/gradle-${GRADLE_VERSION}/bin:${JAVA_HOME}/bin:${ANDROID_HOME}/cmdline-tools/latest/bin:${ANDROID_HOME}/platform-tools:${PATH}

RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    binutils-gold build-essential ca-certificates clang cmake curl git \
    libcurl4-openssl-dev libedit2 libgcc-15-dev libncurses-dev libpython3-dev \
    libsqlite3-0 libssl-dev libstdc++-15-dev libxml2-dev libz3-dev lld ninja-build \
    "openjdk-${JDK_VERSION}-jdk-headless" openssh-client pkg-config python3-jsonschema ripgrep tzdata unzip usbmuxd xz-utils zip zlib1g-dev \
    && rm -rf /var/lib/apt/lists/*

RUN curl -fsSL "https://nodejs.org/dist/v${NODE_VERSION}/node-v${NODE_VERSION}-linux-x64.tar.xz" \
    | tar -xJ -C /usr/local --strip-components=1
RUN npm install -g "playwright@${PLAYWRIGHT_VERSION}" && playwright install --with-deps chromium firefox

# The image build accepts the Android SDK licenses.
RUN curl -fsSL "https://dl.google.com/android/repository/commandlinetools-linux-${ANDROID_CMDLINE_TOOLS_BUILD}_latest.zip" -o /tmp/android.zip \
    && unzip -q /tmp/android.zip -d /tmp \
    && mkdir -p "$ANDROID_HOME/cmdline-tools" \
    && mv /tmp/cmdline-tools "$ANDROID_HOME/cmdline-tools/latest" \
    && rm /tmp/android.zip \
    && (set +o pipefail; yes | sdkmanager --licenses) \
    && sdkmanager --install platform-tools "platforms;android-${ANDROID_API}" "build-tools;${ANDROID_BUILD_TOOLS}" "ndk;${ANDROID_NDK_VERSION}"

RUN curl -fsSL "https://services.gradle.org/distributions/gradle-${GRADLE_VERSION}-bin.zip" -o /tmp/gradle.zip \
    && unzip -q /tmp/gradle.zip -d /opt && rm /tmp/gradle.zip

# Experimental Linux iOS tooling. Use macOS and Xcode for supported iOS builds.
RUN mkdir -p /opt/swift \
    && curl -fsSL "https://download.swift.org/swift-${SWIFT_VERSION}-release/ubuntu2604/swift-${SWIFT_VERSION}-RELEASE/swift-${SWIFT_VERSION}-RELEASE-ubuntu26.04.tar.gz" \
    | tar -xz -C /opt/swift --strip-components=1
RUN curl -fsSL "https://github.com/xtool-org/xtool/releases/download/${XTOOL_VERSION}/xtool-x86_64.AppImage" -o /usr/local/bin/xtool \
    && chmod +x /usr/local/bin/xtool

USER ubuntu
ENV HOME=/home/ubuntu
WORKDIR /home/ubuntu
RUN curl -fsSL https://sh.rustup.rs | sh -s -- -y --no-modify-path --profile minimal --default-toolchain "$RUST_VERSION" \
    && rustup component add rustfmt clippy \
    && rustup target add wasm32-unknown-unknown aarch64-linux-android x86_64-linux-android \
        aarch64-apple-ios aarch64-apple-ios-sim \
    && cargo install --locked "wasm-pack@${WASM_PACK_VERSION}" "cargo-ndk@${CARGO_NDK_VERSION}"

USER root
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    libasound2t64 libgl1 libnss3 libpulse0 libx11-xcb1 libxcb-cursor0 libxkbcommon-x11-0 \
    && rm -rf /var/lib/apt/lists/* \
    && HOME=/root sdkmanager --install emulator "system-images;android-${ANDROID_API};google_apis;x86_64"
ENV PATH=${ANDROID_HOME}/emulator:${PATH}
USER ubuntu
