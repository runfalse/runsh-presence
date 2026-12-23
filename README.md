# RUNSH.PW Rich Presence Studio (Rust)

A native Windows tray application for custom Discord Rich Presence. One executable, direct local Discord IPC, no Node.js, .NET or Discord account token. The settings editor supports custom details/state, images, timer, optional HTTPS link, automatic activity modes, and previews.

## Build
Install Rust for Windows (see rustup.rs), then run:

    cargo test --release --locked
    cargo build --release --locked

Copy the built target/release/runsh-presence.exe into a separate runtime directory. Copy config.example.json to config.json in that directory and enter the Application ID of your own app from the Discord Developer Portal. An Application ID is public; do not enter a bot or user token.

Set imageKey to a Discord asset key or a public HTTPS image URL. The optional runsh-pw.gif and runsh.ico files placed alongside the executable supply the local branded preview and tray icon. They are not required for Discord IPC; without them the app uses a placeholder/default icon. Use only assets you have rights to publish.

Start the executable while Discord desktop is running. Double-click the tray icon or select Settings in its context menu. Select Exit to close. To start with Windows, put a shortcut to the executable in shell:startup. The application stores its settings locally in config.json beside its executable.

Automatic gaming mode is tailored to the original Majestic RP use case; Custom mode lets users specify their own text, image, timer and link.

The app, .toolchain, target, ui-test and legacy backup directories/files are excluded from Git. Do not publish personal configuration or credentials.

The project has no chosen public license yet; the owner can select a license at publication.