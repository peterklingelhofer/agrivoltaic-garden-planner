use app::{DrawPlugin, PlayPlugin};
use bevy::prelude::*;
use bevy::window::WindowResolution;

fn main() -> AppExit {
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(window()),
                ..default()
            })
            .set(AssetPlugin {
                file_path: asset_folder().to_owned(),
                ..default()
            }),
        // the CI run plays a new garden every time, so its frames are the scripts' own and a
        // player's save is never read or written
        PlayPlugin {
            save: if cfg!(feature = "ci") {
                None
            } else {
                app::save_file()
            },
        },
        DrawPlugin,
    ));

    // Bevy's CI hook saves `screenshot-<name>.png` to the working directory and has read its RON
    // file by now, so the run moves into `game/target/ci`, which git ignores
    #[cfg(feature = "ci")]
    {
        app.add_plugins(app::ci::ScriptPlugin);
        let out = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/ci");
        std::fs::create_dir_all(out)
            .and_then(|()| std::env::set_current_dir(out))
            .expect("game/target/ci is writable");
    }

    app.run()
}

/// The game's assets, `game/assets`, from where Bevy reads them. It reads from `BEVY_ASSET_ROOT`
/// where that's set, then from the app crate's folder when cargo runs it, which is two folders below
/// `game`, and otherwise from the executable's folder, so a shipped build carries the folder as
/// `assets` beside its executable
fn asset_folder() -> &'static str {
    let under_cargo = std::env::var_os("BEVY_ASSET_ROOT").is_none()
        && std::env::var_os("CARGO_MANIFEST_DIR").is_some();
    if under_cargo {
        "../../assets"
    } else {
        "assets"
    }
}

/// 1280 by 720 logical pixels. The CI build holds the scale factor at 1, so its frames are 1280
/// by 720 on any display and the screenshot check measures them in logical pixels. It opens
/// focused like any other build: on macOS an unfocused window's captures came back black
fn window() -> Window {
    let resolution = WindowResolution::new(1280, 720);
    #[cfg(feature = "ci")]
    let resolution = resolution.with_scale_factor_override(1.0);
    Window {
        resolution,
        ..default()
    }
}
