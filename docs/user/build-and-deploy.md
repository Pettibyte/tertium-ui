# Build and deploy

Use one Tertium project to build a Web app, an Android app, and an iOS app. If your project has HTTP endpoints, build the server separately.

> This guide sketches the proposed Tertium CLI. Commands, paths, and output are examples, not features of the current prototype.

## Check and preview your app

From the project root, run these commands in the devcontainer:

```console
$ tertium check
Checked 3 screens and 2 HTTP endpoints

$ tertium dev web
Web preview: http://localhost:3000
Watching app/ for screen changes
```

`check` validates screen definitions, Rust bindings, route conflicts, and access declarations. The Web preview refreshes after you change a `.t.json` file. Rebuild the native apps to check their layout and behavior. The Web preview does not start the optional HTTP server.

## Build the apps

Build the Web bundle and a signed Android release:

```console
$ tertium build web --release
Web bundle: dist/web/

$ tertium build android --release
Android App Bundle: dist/android/my-app.aab
```

Use `tertium build android` without `--release` to get a debug APK for testing. Supply Android release signing credentials through your build environment. Tertium generates the platform projects during the build. You can inspect them, but you do not edit them to release the app.

On a Mac with Xcode and signing credentials, run:

```console
$ tertium build ios --release
iOS archive: dist/ios/my-app.xcarchive
```

If you develop on Linux, run the same iOS command on your Mac or macOS CI runner. Check out the same commit there and copy back the archive. Tertium does not provide a remote build service. Use your normal store tooling to upload the Android App Bundle or distribute the iOS archive.

## Deploy the Web app

Publish `dist/web/` to your static host. Serve `.wasm` files as `application/wasm`. For client routes such as `/profile`, configure the host to serve `index.html` on direct visits. Keep asset requests and server endpoints out of that fallback.

## Build and deploy the optional server

Build the [HTTP server](http-server.md) for the operating system and architecture of your deployment host. For example, build on Linux x86-64 for a Linux x86-64 host:

```console
$ tertium build server --release
HTTP server (Linux x86-64): dist/server/my-app-server
```

Copy `dist/server/my-app-server` to the host. Supply secrets and other runtime settings in the server environment. Start the executable under a process manager. For a local check, run it directly:

```console
$ ./dist/server/my-app-server --listen 127.0.0.1:8080
HTTP server: http://127.0.0.1:8080

$ curl --fail http://127.0.0.1:8080/api/time
{"current_time":"2026-04-10T15:04:05Z"}
```

Run `curl` in a second terminal. In production, put the server behind an HTTPS reverse proxy. To serve the app and API from one origin, forward `/api/` to the server and serve the Web bundle for client routes. If you override an endpoint path, forward that path too.

Open `/api/time` on the deployed site to check routing. If the app has a session verifier, sign in and check `/api/whoami`. Tertium builds and serves the endpoint. Your app still owns identity and sessions.
