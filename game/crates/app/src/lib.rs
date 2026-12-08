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
use rules::text::bed_tip;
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
/// A thirsty bed's soil, paler and warmer than `SOIL` as the browser draws it, and still darker
/// than any sprite's leaves while their bed wants water. A design figure, apart from `SOIL` and
/// `SOIL_WET` in lightness, so a bed's state never rests on hue alone (DESIGN.md decision 19)
const SOIL_DRY: Color = Color::srgb_u8(89, 58, 33);
/// A bed's soil watered this morning or rained on, darker than `SOIL` at its hue as the browser
/// draws it. A design figure
const SOIL_WET: Color = Color::srgb_u8(44, 29, 18);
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
/// Rain on the day that wets every bed's soil, in millimeters: a design threshold, the browser's
/// `WETTING_RAIN_MM` in `src/play/session.ts`
const WETTING_RAIN_MM: f64 = 2.0;
/// The marker on a bed whose crop is ripe: the planner's harvest color at its dark theme's value,
/// which the browser's ripe marker wears too
const RIPE: Color = Color::srgb_u8(232, 180, 100);
/// The ripe marker's side in meters, a design figure: a square in the bed's corner that keeps
/// clear of a ripe sprite's oval
const RIPE_M: f64 = 0.3;

/// The layer the text camera alone draws
const TEXT_LAYER: usize = 1;
/// The layer the tip's camera alone draws, over the text and the plot both
const TIP_LAYER: usize = 2;
/// The tip's distance from the cursor, down and to the right, as the planner's tooltip keeps clear
/// of the pointer
const TIP_OFFSET_PX: f32 = 14.0;
/// Between the tip's words and its edge
const TIP_PAD_PX: f32 = 6.0;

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
            .add_systems(Update, (draw, tip).chain().after(Play));
    }
}

#[derive(Component)]
struct PlotCamera;

/// Everything `draw` puts up, which its next run takes down
#[derive(Component)]
struct Drawn;

/// The tip over the bed under the cursor, which `tip`'s next run takes down
#[derive(Component)]
struct Tip;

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
    // the tip, in the text's logical pixels, last, so it lies over the plot as well as the text
    commands.spawn((
        Camera2d,
        Camera {
            order: 2,
            clear_color: ClearColorConfig::None,
            ..default()
        },
        Msaa::Off,
        Projection::Orthographic(OrthographicProjection {
            viewport_origin: Vec2::new(0.0, 1.0),
            ..OrthographicProjection::default_2d()
        }),
        RenderLayers::layer(TIP_LAYER),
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

/// Names the bed under the cursor and what stands in it, as the planner's tooltip names a bed:
/// "Bed 3: tomato, thirsty", in the words of the bed's row, clear of the cursor and over
/// everything. Put up again when the cursor moves or the garden changes, and taken down once the
/// cursor leaves the beds. The plot's camera says what's under the cursor, and it's inactive while
/// a card is open in the plot's place, so no tip shows through a card
fn tip(
    mut commands: Commands,
    garden: Res<GardenState>,
    windows: Query<&Window, With<PrimaryWindow>>,
    plot_cameras: Query<(&Camera, &GlobalTransform), With<PlotCamera>>,
    tips: Query<Entity, With<Tip>>,
    mut shown: Local<Option<(usize, Vec2)>>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let Ok((camera, placed)) = plot_cameras.single() else {
        return;
    };
    let under = window
        .cursor_position()
        .filter(|_| camera.is_active)
        .and_then(|cursor| {
            let spot = camera.viewport_to_world_2d(placed, cursor).ok()?;
            Some((bed_under(&garden.0, spot)?, cursor))
        });
    if under == *shown && !garden.is_changed() {
        return;
    }
    *shown = under;
    for entity in &tips {
        commands.entity(entity).despawn();
    }
    let Some((index, cursor)) = under else {
        return;
    };
    let words = screen::ascii(&format!(
        "{}: {}",
        garden.0.beds[index].label,
        bed_tip(&garden.0, index)
    ));
    let size = Vec2::new(
        screen::text_width(words.chars().count()),
        screen::text_height(1),
    ) + 2.0 * TIP_PAD_PX;
    let corner = tip_corner(cursor, size, window.size());
    let layer = RenderLayers::layer(TIP_LAYER);
    // a one-pixel border in the text's color, the window's color inside it, and the words
    commands.spawn((
        Tip,
        Sprite::from_color(BORDER, size + 2.0),
        Anchor::TOP_LEFT,
        Transform::from_xyz(corner.x - 1.0, 1.0 - corner.y, 0.0),
        layer.clone(),
    ));
    commands.spawn((
        Tip,
        Sprite::from_color(CLEAR, size),
        Anchor::TOP_LEFT,
        Transform::from_xyz(corner.x, -corner.y, 1.0),
        layer.clone(),
    ));
    commands.spawn((
        Tip,
        Text2d::new(words),
        TextFont::from_font_size(screen::FONT_PX),
        TextColor(TEXT),
        TextLayout::no_wrap(),
        Anchor::TOP_LEFT,
        Transform::from_xyz(corner.x + TIP_PAD_PX, -(corner.y + TIP_PAD_PX), 2.0),
        layer,
    ));
}

/// The bed `spot` lies on, in meters on the plot, or `None` over the ground, the row or the margin
fn bed_under(garden: &Garden, spot: Vec2) -> Option<usize> {
    garden.beds.iter().position(|bed| {
        let area = bed.footprint;
        (area.x..=area.x + area.width).contains(&f64::from(spot.x))
            && (area.y..=area.y + area.length).contains(&f64::from(spot.y))
    })
}

/// The tip's top-left corner in logical pixels: clear of the cursor, down and to the right, and
/// moved back inside the window where that would put it past the right or the bottom edge
fn tip_corner(cursor: Vec2, size: Vec2, window: Vec2) -> Vec2 {
    (cursor + TIP_OFFSET_PX)
        .min(window - size - TIP_PAD_PX)
        .max(Vec2::ZERO)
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

/// The plot's ground, its beds with the chosen one bordered, each bed's soil pale while it's
/// thirsty and dark once watered or rained on, a sprite for each planting in the ground and for
/// one a frost took, a marker on a bed whose crop is ripe, and the row
fn draw_plot(commands: &mut Commands, garden: &Garden, screen: &Screen, canvas: &mut Canvas) {
    commands.spawn((Drawn, rectangle(garden.plot, GROUND, 0.0)));
    let rained = garden.weather.day(garden.day).rain_mm >= WETTING_RAIN_MM;
    for (index, bed) in garden.beds.iter().enumerate() {
        if Some(index) == screen.bed {
            let around = Footprint {
                x: bed.footprint.x - BORDER_M,
                y: bed.footprint.y - BORDER_M,
                width: bed.footprint.width + 2.0 * BORDER_M,
                length: bed.footprint.length + 2.0 * BORDER_M,
            };
            commands.spawn((Drawn, rectangle(around, BORDER, 1.0)));
        }
        let word = garden.status_word(index);
        // a bed the day's rain left thirsty stays pale, as the browser draws it
        let soil = match word {
            "thirsty" => SOIL_DRY,
            _ if bed.watered_mm > 0.0 || rained => SOIL_WET,
            _ => SOIL,
        };
        commands.spawn((Drawn, rectangle(bed.footprint, soil, 2.0)));
        if word == "ready" {
            // the near corner, southwest with north up, over the sprite's marks and under the row
            let corner = Footprint {
                width: RIPE_M,
                length: RIPE_M,
                ..bed.footprint
            };
            commands.spawn((Drawn, rectangle(corner, RIPE, 3.5)));
        }
        let shown = match word {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bed_under_a_spot_is_found_and_the_ground_is_under_none() {
        let garden = Garden::amherst().expect("Amherst and the shipped tables load");
        for (index, bed) in garden.beds.iter().enumerate() {
            assert_eq!(bed_under(&garden, center_of(bed.footprint)), Some(index));
        }
        let plot = garden.plot;
        let off = Vec2::new(plot.x as f32 - 1.0, plot.y as f32 - 1.0);
        assert_eq!(bed_under(&garden, off), None);
    }

    #[test]
    fn the_three_soils_step_apart_in_lightness_from_wet_to_dry() {
        // CIE lightness, 0 for black and 100 for white
        let lightness = |color: Color| Laba::from(color).lightness * 100.0;
        // the least step in lightness the palette keeps, a design floor
        let step = 5.0;
        let [wet, soil, dry] = [SOIL_WET, SOIL, SOIL_DRY].map(lightness);
        assert!(
            soil - wet >= step && dry - soil >= step,
            "wet {wet:.1}, soil {soil:.1}, dry {dry:.1}"
        );
        // a thirsty plant's leaves stay lighter than its pale soil
        for group in [
            HabitGroup::Leaves,
            HabitGroup::Upright,
            HabitGroup::Bush,
            HabitGroup::Vine,
            HabitGroup::Tree,
        ] {
            let leaves = lightness(paint_color(group, Paint::Leaf, Tone::Thirsty));
            assert!(
                leaves - dry >= step,
                "{group:?} at {leaves:.1}, dry {dry:.1}"
            );
        }
        // the ground and the ripe marker stand out from the palest soil, and so from all three
        assert!(lightness(GROUND) - dry >= step);
        assert!(lightness(RIPE) - dry >= step);
    }

    #[test]
    fn a_tip_sits_clear_of_the_cursor_and_inside_the_window() {
        let size = Vec2::new(200.0, 30.0);
        let window = Vec2::new(1280.0, 720.0);
        assert_eq!(
            tip_corner(Vec2::new(100.0, 100.0), size, window),
            Vec2::new(114.0, 114.0)
        );
        let corner = tip_corner(Vec2::new(1270.0, 710.0), size, window);
        assert!(corner.x + size.x <= window.x && corner.y + size.y <= window.y);
        assert_eq!(tip_corner(Vec2::ZERO, window * 2.0, window), Vec2::ZERO);
    }
}
