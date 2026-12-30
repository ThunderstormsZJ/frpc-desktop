fn main() {
    // Only the desktop target embeds Tauri's generated context and resources;
    // the fnOS server build compiles without the `desktop` feature.
    if std::env::var_os("CARGO_FEATURE_DESKTOP").is_some() {
        tauri_build::build();
    }
}
