//! The game's Bevy shell over `rules` (DESIGN.md 4.1). `PlayPlugin` holds the garden and the
//! screen over it, saves the garden after every verb and hands each key to `rules::screen::press`
//! as the rules' own (`keys`), and `DrawPlugin` draws what `screen` lays out: the plot in meters
//! through one camera, and the text and an open field guide card in logical pixels through another.
//! A headless test runs `PlayPlugin` alone, and `script` holds the scripted play the tests and the
//! CI run share

#[cfg(feature = "ci")]
pub mod ci;
pub mod keys;
pub mod screen;
pub mod script;

use std::f32::consts::FRAC_PI_2;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ScalingMode, Viewport};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::view::Msaa;
use bevy::sprite::Anchor;
use bevy::window::PrimaryWindow;
use rules::screen::{Key, Screen, press};
use rules::{
    Footprint, Garden, HabitGroup, Library, Outcome, Paint, Shape, SpriteSpec, amherst_place,
    growth, habit_group,
};
use screen::Area;

/// The garden `rules` owns, as the app's resource
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct GardenState(pub Garden);

/// The screen over the garden, `rules::screen::Screen`, as the app's resource
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct ScreenState(pub Screen);

/// The systems that change the garden and the screen, which the drawing follows in the same frame
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Play;

/// The file the garden is saved to
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct SaveFile(pub PathBuf);

/// The garden and the keys, with no rendering. With a save file, the garden the file holds comes
/// back at launch, and every verb the rules apply saves it again, as does a new garden
pub struct PlayPlugin {
    pub save: Option<PathBuf>,
}

impl Plugin for PlayPlugin {
    fn build(&self, app: &mut App) {
        let garden = launch(self.save.as_deref());
        app.insert_resource(ScreenState(Screen::new(&garden)))
            .insert_resource(GardenState(garden))
            .add_systems(Update, read_keys.in_set(Play).run_if(a_key_went_down));
        if let Some(path) = &self.save {
            app.insert_resource(SaveFile(path.clone()));
        }
    }
}

/// The save file `AGV_GAME_SAVE` names, and otherwise `garden.json` in an
/// `agrivoltaic-garden-planner` folder in the platform's data folder. `None` where the platform
/// has no data folder
pub fn save_file() -> Option<PathBuf> {
    std::env::var_os("AGV_GAME_SAVE")
        .map(PathBuf::from)
        .or_else(|| {
            dirs::data_dir().map(|folder| {
                folder
                    .join("agrivoltaic-garden-planner")
                    .join("garden.json")
            })
        })
}

/// The garden at launch: the one the save file holds where the file restores, and a new one
/// otherwise. A file that doesn't restore is renamed with `.broken` appended, and a warning says
/// why
fn launch(save: Option<&Path>) -> Garden {
    let new = || Garden::amherst().expect("Amherst's files and the planner's tables load");
    let Some(path) = save else {
        return new();
    };
    let why = match std::fs::read_to_string(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return new(),
        Err(error) => error.to_string(),
        Ok(json) => {
            let place = amherst_place().expect("Amherst's files load");
            let library = Library::shipped().expect("the planner's tables load");
            match Garden::restore(&json, place, library) {
                Ok(garden) => return garden,
                Err(error) => error.to_string(),
            }
        }
    };
    let broken = appended(path, ".broken");
    match std::fs::rename(path, &broken) {
        Ok(()) => warn!(
            "{} didn't restore, so a new garden starts and the file is now {}: {why}",
            path.display(),
            broken.display()
        ),
        Err(error) => warn!(
            "{} didn't restore, so a new garden starts: {why}. Renaming it failed: {error}",
            path.display()
        ),
    }
    new()
}

/// Saves the garden: written beside the file first and then moved over it, so a write cut short
/// never replaces the last whole save
fn write_save(garden: &Garden, path: &Path) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let written = appended(path, ".new");
    std::fs::write(&written, garden.save())?;
    std::fs::rename(&written, path)
}

/// The path with `suffix` added to its file name, as in `garden.json.broken`
fn appended(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn a_key_went_down(keys: Res<ButtonInput<KeyCode>>) -> bool {
    keys.get_just_pressed().len() > 0
}

/// Each key that went down this frame and that the game reads, in `Key`'s order. A held key counts
/// once. A key that brings a morning or the season's close saves the garden where there's a save
/// file. With `RUST_LOG=info,app=debug` each key is logged with what came of it, for a playtest's
/// record
fn read_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut garden: ResMut<GardenState>,
    mut screen: ResMut<ScreenState>,
    save: Option<Res<SaveFile>>,
) {
    let mut pressed: Vec<(Key, KeyCode)> = keys
        .get_just_pressed()
        .filter_map(|&code| Some((keys::key_of(code)?, code)))
        .collect();
    pressed.sort_by_key(|&(key, _)| key);
    for (key, code) in pressed {
        let outcome = press(key, &mut garden.0, &mut screen.0);
        debug!(
            "{code:?} on day {}: {}",
            garden.0.day,
            match outcome {
                None => "the screen",
                Some(Outcome::Day(_)) => "a morning",
                Some(Outcome::Season(_)) => "the season's close",
                Some(Outcome::Refused(_)) => "refused",
            }
        );
        let applied = matches!(outcome, Some(Outcome::Day(_) | Outcome::Season(_)));
        if let Some(SaveFile(path)) = save.as_deref().filter(|_| applied)
            && let Err(error) = write_save(&garden.0, path)
        {
            warn!("The garden wasn't saved to {}: {error}", path.display());
        }
    }
}

/// The window behind everything
pub const CLEAR: Color = Color::srgb_u8(24, 26, 23);
/// All the text, 13.9 to 1 against `CLEAR` by WCAG's formula, which `tests/screenshot.rs` checks
pub const TEXT: Color = Color::srgb_u8(232, 229, 220);
const GROUND: Color = Color::srgb_u8(150, 128, 98);
const SOIL: Color = Color::srgb_u8(66, 45, 30);
const ROW: Color = Color::srgb_u8(18, 18, 20);
/// The chosen bed's border, as light as the text
const BORDER: Color = TEXT;

/// The border's width around the chosen bed, in meters
const BORDER_M: f64 = 0.08;
/// A planting a frost took, until its bed is sown again
const FROSTED: Color = Color::srgb_u8(150, 150, 146);
/// A stem, trunk, cane or stake against its leaves' color
const WOOD_SHADE: f32 = 0.6;
/// Leaves and wood while the bed wants water
const THIRSTY_SHADE: f32 = 0.6;

/// The layer the text camera alone draws
const TEXT_LAYER: usize = 1;

/// A mark's color by the crop's habit, from Okabe and Ito's palette for color vision deficiency:
/// the five differ in lightness as well as hue
fn habit_color(group: HabitGroup) -> Color {
    match group {
        HabitGroup::Leaves => Color::srgb_u8(0, 158, 115),
        HabitGroup::Upright => Color::srgb_u8(240, 228, 66),
        HabitGroup::Bush => Color::srgb_u8(230, 159, 0),
        HabitGroup::Vine => Color::srgb_u8(86, 180, 233),
        HabitGroup::Tree => Color::srgb_u8(213, 94, 0),
    }
}

/// How a planting looks this morning
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tone {
    Growing,
    Thirsty,
    Frosted,
}

/// The color a sprite's shape is painted: the habit group's for leaves, darker for wood, darker
/// again while the bed wants water, and gray once a frost took the planting
fn paint_color(group: HabitGroup, paint: Paint, tone: Tone) -> Color {
    let base = match tone {
        Tone::Frosted => FROSTED,
        Tone::Growing | Tone::Thirsty => habit_color(group),
    };
    let wood = match paint {
        Paint::Leaf => 1.0,
        Paint::Wood => WOOD_SHADE,
    };
    let thirst = if tone == Tone::Thirsty {
        THIRSTY_SHADE
    } else {
        1.0
    };
    let srgba = base.to_srgba();
    let shade = wood * thirst;
    Color::srgb(srgba.red * shade, srgba.green * shade, srgba.blue * shade)
}

/// The cameras, then the plot and the text redrawn whenever the garden, the screen or the window's
/// size changes
pub struct DrawPlugin;

impl Plugin for DrawPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(CLEAR))
            .add_systems(Startup, (spawn_cameras, title_window, load_watercolors))
            .add_systems(Update, draw.after(Play));
    }
}

#[derive(Component)]
struct PlotCamera;

/// Everything `draw` puts up, which its next run takes down
#[derive(Component)]
struct Drawn;

/// The twelve watercolors, loaded at startup and held, so a card's picture is ready when it opens
#[derive(Resource)]
struct Watercolors {
    _held: Vec<Handle<Image>>,
}

fn load_watercolors(mut commands: Commands, assets: Res<AssetServer>, garden: Res<GardenState>) {
    let library = &garden.0.library;
    let images = library
        .crops
        .iter()
        .filter_map(|crop| library.watercolor_for(&crop.id))
        .map(|image| assets.load(image.path))
        .collect();
    commands.insert_resource(Watercolors { _held: images });
}

/// What `draw` takes down, and what it makes shapes and pictures with
#[derive(SystemParam)]
struct Canvas<'w, 's> {
    drawn: Query<'w, 's, Entity, With<Drawn>>,
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<ColorMaterial>>,
    assets: Res<'w, AssetServer>,
}

fn spawn_cameras(mut commands: Commands, garden: Res<GardenState>) {
    // the text, in logical pixels from the window's top-left corner, first, over the clear color
    commands.spawn((
        Camera2d,
        Camera {
            order: 0,
            ..default()
        },
        Msaa::Off,
        Projection::Orthographic(OrthographicProjection {
            viewport_origin: Vec2::new(0.0, 1.0),
            ..OrthographicProjection::default_2d()
        }),
        RenderLayers::layer(TEXT_LAYER),
    ));
    // the plot, in meters from its southwest corner, fitted to its viewport over the text's frame
    let plot = garden.0.plot;
    let (min_width, min_height) = screen::plot_view(&plot);
    commands.spawn((
        PlotCamera,
        Camera2d,
        Camera {
            order: 1,
            clear_color: ClearColorConfig::None,
            ..default()
        },
        Msaa::Off,
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::AutoMin {
                min_width,
                min_height,
            },
            ..OrthographicProjection::default_2d()
        }),
        Transform::from_xyz(
            (plot.x + plot.width / 2.0) as f32,
            (plot.y + plot.length / 2.0) as f32,
            0.0,
        ),
    ));
}

/// The window takes the place's name
fn title_window(garden: Res<GardenState>, mut windows: Query<&mut Window, With<PrimaryWindow>>) {
    for mut window in &mut windows {
        window.title = garden.0.place.site.label.clone();
    }
}

/// Takes down what was drawn and puts up the screen's layout for the garden as it is now: the
/// text, then the plot, or in its place the open card
fn draw(
    mut commands: Commands,
    garden: Res<GardenState>,
    screen: Res<ScreenState>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut plot_cameras: Query<&mut Camera, With<PlotCamera>>,
    mut drawn_at: Local<Option<Vec2>>,
    mut canvas: Canvas,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let size = window.size();
    if size.min_element() < 1.0 {
        return;
    }
    if !garden.is_changed() && !screen.is_changed() && *drawn_at == Some(size) {
        return;
    }
    *drawn_at = Some(size);
    for entity in &canvas.drawn {
        commands.entity(entity).despawn();
    }

    let layout = screen::layout(&garden.0, &screen.0, (size.x, size.y));
    let card_text = layout.card.iter().flat_map(|card| &card.paragraphs);
    for paragraph in layout.paragraphs.iter().chain(card_text) {
        commands.spawn((
            Drawn,
            Text2d::new(paragraph.lines.join("\n")),
            TextFont::from_font_size(screen::FONT_PX),
            TextColor(TEXT),
            TextLayout::no_wrap(),
            Anchor::TOP_LEFT,
            Transform::from_xyz(paragraph.area.x, -paragraph.area.y, 0.0),
            RenderLayers::layer(TEXT_LAYER),
        ));
    }
    if let Some(picture) = layout.card.as_ref().and_then(|card| card.picture.as_ref()) {
        let area = picture.area;
        commands.spawn((
            Drawn,
            Sprite {
                image: canvas.assets.load(picture.path.clone()),
                custom_size: Some(Vec2::new(area.width, area.height)),
                ..default()
            },
            Anchor::TOP_LEFT,
            Transform::from_xyz(area.x, -area.y, 0.0),
            RenderLayers::layer(TEXT_LAYER),
        ));
    }
    let card_open = layout.card.is_some();
    for mut camera in &mut plot_cameras {
        camera.viewport = viewport(layout.viewport, window);
        camera.is_active = !card_open && camera.viewport.is_some();
    }
    if !card_open {
        draw_plot(&mut commands, &garden.0, &screen.0, &mut canvas);
    }
}

/// The viewport in the window's physical pixels, `None` where none of it fits
fn viewport(area: Area, window: &Window) -> Option<Viewport> {
    let scale = window.scale_factor();
    let limit = window.physical_size();
    let corner = UVec2::new(
        (area.x * scale).round().max(0.0) as u32,
        (area.y * scale).round().max(0.0) as u32,
    );
    let room = limit.saturating_sub(corner);
    let size = UVec2::new(
        ((area.width * scale).round() as u32).min(room.x),
        ((area.height * scale).round() as u32).min(room.y),
    );
    (size.min_element() > 0).then(|| Viewport {
        physical_position: corner,
        physical_size: size,
        ..default()
    })
}

/// The plot's ground, its beds with the chosen one bordered, a sprite for each planting in the
/// ground and for one a frost took, and the row
fn draw_plot(commands: &mut Commands, garden: &Garden, screen: &Screen, canvas: &mut Canvas) {
    commands.spawn((Drawn, rectangle(garden.plot, GROUND, 0.0)));
    for (index, bed) in garden.beds.iter().enumerate() {
        if index == screen.bed {
            let around = Footprint {
                x: bed.footprint.x - BORDER_M,
                y: bed.footprint.y - BORDER_M,
                width: bed.footprint.width + 2.0 * BORDER_M,
                length: bed.footprint.length + 2.0 * BORDER_M,
            };
            commands.spawn((Drawn, rectangle(around, BORDER, 1.0)));
        }
        commands.spawn((Drawn, rectangle(bed.footprint, SOIL, 2.0)));
        let shown = match garden.status_word(index) {
            "frosted" => bed
                .plantings
                .last()
                .map(|planting| (planting, Tone::Frosted)),
            word => bed
                .standing()
                .filter(|planting| planting.in_ground(garden.day))
                .map(|planting| {
                    let tone = if word == "thirsty" {
                        Tone::Thirsty
                    } else {
                        Tone::Growing
                    };
                    (planting, tone)
                }),
        };
        let Some((planting, tone)) = shown else {
            continue;
        };
        let Some(crop) = garden.library.crop(&planting.planting.crop_id) else {
            continue;
        };
        let spec = SpriteSpec::for_crop(crop, f64::from(growth(garden, planting)));
        let group = habit_group(crop.footprint.habit);
        draw_sprite(
            commands,
            canvas,
            &spec,
            center_of(bed.footprint),
            group,
            tone,
        );
    }
    commands.spawn((Drawn, rectangle(garden.row.footprint, ROW, 4.0)));
}

/// A planting's sprite at its spot, back to front over its bed: an ellipse or a triangle as a 2D
/// mesh, a rectangle as a sprite, and a stem as a sprite turned along its line
fn draw_sprite(
    commands: &mut Commands,
    canvas: &mut Canvas,
    spec: &SpriteSpec,
    spot: Vec2,
    group: HabitGroup,
    tone: Tone,
) {
    let at = |point: [f64; 2]| spot + Vec2::new(point[0] as f32, point[1] as f32);
    for (index, mark) in spec.marks.iter().enumerate() {
        let color = paint_color(group, mark.paint, tone);
        let z = 3.0 + 0.01 * index as f32;
        match mark.shape {
            Shape::Ellipse { center, size } => {
                let ellipse = Ellipse::new(size[0] as f32 / 2.0, size[1] as f32 / 2.0);
                commands.spawn((
                    Drawn,
                    Mesh2d(canvas.meshes.add(ellipse)),
                    MeshMaterial2d(canvas.materials.add(color)),
                    Transform::from_translation(at(center).extend(z)),
                ));
            }
            Shape::Rectangle { center, size } => {
                commands.spawn((
                    Drawn,
                    Sprite::from_color(color, Vec2::new(size[0] as f32, size[1] as f32)),
                    Transform::from_translation(at(center).extend(z)),
                ));
            }
            Shape::Triangle { corners } => {
                let [a, b, c] = corners.map(|corner| Vec2::new(corner[0] as f32, corner[1] as f32));
                commands.spawn((
                    Drawn,
                    Mesh2d(canvas.meshes.add(Triangle2d::new(a, b, c))),
                    MeshMaterial2d(canvas.materials.add(color)),
                    Transform::from_translation(spot.extend(z)),
                ));
            }
            Shape::Stem { from, to, width } => {
                let (from, to) = (at(from), at(to));
                let along = to - from;
                commands.spawn((
                    Drawn,
                    Sprite::from_color(color, Vec2::new(width as f32, along.length())),
                    Transform::from_translation(((from + to) / 2.0).extend(z))
                        .with_rotation(Quat::from_rotation_z(along.to_angle() - FRAC_PI_2)),
                ));
            }
        }
    }
}

fn center_of(area: Footprint) -> Vec2 {
    Vec2::new(
        (area.x + area.width / 2.0) as f32,
        (area.y + area.length / 2.0) as f32,
    )
}

/// A footprint as a sprite in meters, `x` east and `y` north
fn rectangle(area: Footprint, color: Color, z: f32) -> (Sprite, Transform) {
    let center = center_of(area);
    (
        Sprite::from_color(color, Vec2::new(area.width as f32, area.length as f32)),
        Transform::from_xyz(center.x, center.y, z),
    )
}
