//! Checks the PNGs the CI screenshot run leaves in `game/target/ci` against the screen's own
//! layout. Run it after that run:
//! `cargo test -p app --test screenshot -- --ignored`
//!
//! Each frame is replayed from a new garden through the scripts the run played, so its strings
//! are the ones on screen, and its boxes come from the font size alone. A frame passes when the
//! top line's box holds text, no two boxes overlap and none reaches the plot's viewport, and
//! nothing but the clear color lies outside the boxes and the plot. With a field guide card open
//! in the plot's place, the card's boxes, its watercolor's credit among them, lie inside the
//! card's area and overlap nothing, the watercolor's region is drawn and is left out of the
//! stray-pixel check, and the plot's region is held to it. The text color against the clear color
//! is at least 4.5 to 1 by WCAG's formula, as set and as rendered

use app::screen::{self, Area};
use app::{CLEAR, TEXT, script};
use bevy::asset::RenderAssetUsages;
use bevy::color::Color;
use bevy::image::{CompressedImageFormats, Image, ImageSampler, ImageType};

/// How far antialiasing and the viewport's rounding may carry a pixel past its box
const SLACK_PX: f32 = 2.0;

fn rgb(color: Color) -> [u8; 3] {
    let srgba = color.to_srgba();
    [srgba.red, srgba.green, srgba.blue].map(|channel| (channel * 255.0).round() as u8)
}

/// WCAG 2's relative luminance of an sRGB color
fn luminance(color: [u8; 3]) -> f64 {
    let [red, green, blue] = color.map(|channel| {
        let channel = f64::from(channel) / 255.0;
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

/// WCAG 2's contrast ratio, the lighter color's luminance over the darker's, each plus 0.05
fn contrast(one: [u8; 3], other: [u8; 3]) -> f64 {
    let (one, other) = (luminance(one), luminance(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

fn grown(area: &Area, by: f32) -> Area {
    Area {
        x: area.x - by,
        y: area.y - by,
        width: area.width + 2.0 * by,
        height: area.height + 2.0 * by,
    }
}

/// Whether the pixel's center lies inside the area
fn holds(area: &Area, x: u32, y: u32) -> bool {
    let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
    x >= area.x && x <= area.right() && y >= area.y && y <= area.bottom()
}

#[test]
#[ignore = "reads the PNGs the CI screenshot run writes, so it runs after that run"]
fn the_frames_hold_their_text_where_the_layout_puts_it() {
    let clear = rgb(CLEAR);
    let text = rgb(TEXT);
    let set = contrast(text, clear);
    println!("text against the clear color: {set:.1} to 1");
    assert!(set >= 4.5, "{set:.2} to 1");

    for (name, garden, screen) in script::ci_frames() {
        let path = format!(
            "{}/../../target/ci/screenshot-{name}.png",
            env!("CARGO_MANIFEST_DIR")
        );
        let bytes = std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
        let pixels = Image::from_buffer(
            &bytes,
            ImageType::Extension("png"),
            CompressedImageFormats::NONE,
            true,
            ImageSampler::Default,
            RenderAssetUsages::default(),
        )
        .expect("the screenshot decodes as a PNG")
        .try_into_dynamic()
        .expect("the screenshot is an 8-bit image")
        .to_rgb8();
        let (width, height) = pixels.dimensions();
        // the CI build holds the scale factor at 1, so a pixel is a logical pixel
        let layout = screen::layout(&garden, &screen, (width as f32, height as f32));
        let boxes: Vec<Area> = layout
            .paragraphs
            .iter()
            .map(|paragraph| paragraph.area)
            .collect();

        for (index, area) in boxes.iter().enumerate() {
            assert!(
                !area.overlaps(&layout.viewport),
                "{name}: {} reaches the plot",
                layout.paragraphs[index].name
            );
            for (other, next) in boxes.iter().zip(&layout.paragraphs).skip(index + 1) {
                assert!(
                    !area.overlaps(other),
                    "{name}: {} overlaps {}",
                    layout.paragraphs[index].name,
                    next.name
                );
            }
        }

        // an open card's boxes lie in its area, and none overlaps another, the column or the band
        let card_boxes: Vec<(&str, Area)> = layout
            .card
            .iter()
            .flat_map(|card| {
                card.paragraphs
                    .iter()
                    .map(|paragraph| (paragraph.name, paragraph.area))
                    .chain(card.picture.iter().map(|picture| ("picture", picture.area)))
            })
            .collect();
        if let Some(card) = &layout.card {
            for (index, (part, area)) in card_boxes.iter().enumerate() {
                assert!(
                    area.x >= card.area.x
                        && area.y >= card.area.y
                        && area.right() <= card.area.right() + SLACK_PX
                        && area.bottom() <= card.area.bottom() + SLACK_PX,
                    "{name}: the card's {part} leaves its area"
                );
                for (other, next) in &card_boxes[index + 1..] {
                    assert!(
                        !area.overlaps(next),
                        "{name}: the card's {part} overlaps {other}"
                    );
                }
                for (paragraph, outside) in layout.paragraphs.iter().zip(&boxes) {
                    assert!(
                        !area.overlaps(outside),
                        "{name}: the card's {part} overlaps {}",
                        paragraph.name
                    );
                }
            }
            // the watercolor is drawn: most of its region is off the clear color
            if let Some(picture) = &card.picture {
                let inside: Vec<bool> = pixels
                    .enumerate_pixels()
                    .filter(|(x, y, _)| holds(&picture.area, *x, *y))
                    .map(|(_, _, pixel)| pixel.0 != clear)
                    .collect();
                let painted = inside.iter().filter(|&&off| off).count();
                assert!(
                    painted * 2 > inside.len(),
                    "{name}: {painted} of {} pixels of the watercolor are drawn",
                    inside.len()
                );
            }
        }

        // the top line's box holds text, and its brightest pixel stands out from the clear color
        let top = &layout.paragraphs[0];
        assert_eq!(top.name, "top");
        let mut inked = 0;
        let mut brightest = clear;
        for (x, y, pixel) in pixels.enumerate_pixels() {
            if pixel.0 != clear && holds(&top.area, x, y) {
                inked += 1;
                if luminance(pixel.0) > luminance(brightest) {
                    brightest = pixel.0;
                }
            }
        }
        let rendered = contrast(brightest, clear);
        assert!(
            inked > 100,
            "{name}: {inked} text pixels in the top line's box"
        );
        assert!(
            rendered >= 4.5,
            "{name}: rendered text at {rendered:.2} to 1"
        );

        // nothing else is drawn: every pixel off the clear color lies in a box, on the plot or,
        // with a card open in the plot's place, on the card's boxes and its watercolor
        assert_eq!(pixels.get_pixel(0, 0).0, clear, "{name}: the corner");
        let drawn_where: Vec<Area> = match &layout.card {
            Some(_) => card_boxes.iter().map(|(_, area)| *area).collect(),
            None => vec![layout.plot],
        };
        let allowed: Vec<Area> = boxes
            .iter()
            .chain(&drawn_where)
            .map(|area| grown(area, SLACK_PX))
            .collect();
        let stray: Vec<(u32, u32)> = pixels
            .enumerate_pixels()
            .filter(|(x, y, pixel)| {
                pixel.0 != clear && !allowed.iter().any(|area| holds(area, *x, *y))
            })
            .map(|(x, y, _)| (x, y))
            .collect();
        assert!(
            stray.is_empty(),
            "{name}: {} pixels drawn outside the boxes and the plot, the first {:?}",
            stray.len(),
            &stray[..stray.len().min(8)]
        );

        println!(
            "{name}: {width} by {height} px, {} bytes, {} boxes, {inked} text pixels in the top \
             line, its brightest {rendered:.1} to 1",
            bytes.len(),
            boxes.len()
        );
        let card_text = layout.card.iter().flat_map(|card| &card.paragraphs);
        for paragraph in layout.paragraphs.iter().chain(card_text) {
            for line in &paragraph.lines {
                println!("  {:>13} | {line}", paragraph.name);
            }
        }
        if let Some(picture) = layout.card.as_ref().and_then(|card| card.picture.as_ref()) {
            println!(
                "  {:>13} | {} at {:?}",
                "picture", picture.path, picture.area
            );
        }
    }
}
