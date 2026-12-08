//! The game with no window and no renderer: `MinimalPlugins` and `PlayPlugin`. The test plays
//! the part of Bevy's `InputPlugin` and writes the key state the game reads. A test that saves
//! hands the plugin a file of its own in the temporary folder, where `AGV_GAME_SAVE` would name
//! one for the app: the tests run side by side in one process, which shares one environment

use std::path::PathBuf;

use app::keys::key_of;
use app::script::keys_for;
use app::{GardenState, PlayPlugin, ScreenState};
use bevy::prelude::*;
use rules::bots::caretaker;
use rules::screen::{Key, Page};
use rules::{Garden, Outcome, Verb, apply};

fn game(save: Option<PathBuf>) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, PlayPlugin { save }))
        .init_resource::<ButtonInput<KeyCode>>();
    app
}

/// The keyboard's key for one of the rules' keys, the top row's for a digit: `key_of` the other way
fn code_of(key: Key) -> KeyCode {
    const DIGITS: [KeyCode; 9] = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    let code = match key {
        Key::Digit(digit) => DIGITS[usize::from(digit) - 1],
        Key::P => KeyCode::KeyP,
        Key::W => KeyCode::KeyW,
        Key::H => KeyCode::KeyH,
        Key::D => KeyCode::KeyD,
        Key::I => KeyCode::KeyI,
        Key::B => KeyCode::KeyB,
        Key::G => KeyCode::KeyG,
        Key::N => KeyCode::KeyN,
        Key::Space => KeyCode::Space,
        Key::Enter => KeyCode::Enter,
        Key::Escape => KeyCode::Escape,
        Key::Left => KeyCode::ArrowLeft,
        Key::Right => KeyCode::ArrowRight,
        Key::Up => KeyCode::ArrowUp,
        Key::Down => KeyCode::ArrowDown,
    };
    assert_eq!(key_of(code), Some(key), "the app reads {code:?} as {key:?}");
    code
}

/// One frame with the key down and one with it back up, as `InputPlugin` writes a press
fn press(app: &mut App, key: KeyCode) {
    for down in [true, false] {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.clear();
        if down {
            keys.press(key);
        } else {
            keys.release(key);
        }
        app.update();
    }
}

#[test]
fn the_caretakers_first_season_through_the_keys_is_the_rules_own() {
    let mut app = game(None);
    let mut rules_garden = app.world().resource::<GardenState>().0.clone();
    let mut verbs = 0;
    let mut keys = 0;
    loop {
        // the bot reads the morning the app holds, and its verb goes to the app as keys and to
        // the rules as itself
        let garden = &app.world().resource::<GardenState>().0;
        let verb = caretaker(garden).unwrap_or(Verb::EndDay);
        let pressed = keys_for(&verb, garden).expect("the Caretaker's verbs all have keys");
        for key in &pressed {
            press(&mut app, code_of(*key));
        }
        keys += pressed.len();
        verbs += 1;
        let outcome = apply(&mut rules_garden, verb.clone());
        assert!(
            !matches!(outcome, Outcome::Refused(_)),
            "the rules refused {verb:?}"
        );
        assert!(
            app.world().resource::<GardenState>().0 == rules_garden,
            "the keys for verb {verbs}, {verb:?}, left a different garden"
        );
        if matches!(outcome, Outcome::Season(_)) {
            break;
        }
    }
    println!("{verbs} verbs through {keys} keys");
    assert_eq!(rules_garden.season, 2);
    // a planting ended in every bed, the plan's annuals sown on their days
    let outcomes = &rules_garden.reports[0].outcomes;
    assert!(
        rules_garden
            .beds
            .iter()
            .all(|bed| outcomes.iter().any(|outcome| outcome.bed_id == bed.id))
    );
    // the screen followed the rules to the boundary
    let screen = &app.world().resource::<ScreenState>().0;
    assert_eq!(screen.page, Page::Plan);
    assert_eq!(
        screen
            .boundary
            .as_ref()
            .map(|boundary| boundary.report.season),
        Some(1)
    );
}

#[test]
fn g_and_a_digit_open_an_earned_card_and_escape_closes_it_with_no_verb() {
    let mut app = game(None);
    // a harvest of kale in an earlier season earned its card
    app.world_mut()
        .resource_mut::<GardenState>()
        .0
        .history
        .push(rules::SeasonRecord {
            season: 1,
            year: Some(2022),
            bed_id: "bed-1".to_owned(),
            crop_id: "kale".to_owned(),
            harvested: true,
        });
    let before = app.world().resource::<GardenState>().0.clone();
    press(&mut app, KeyCode::KeyG);
    press(&mut app, KeyCode::Digit1);
    let card = |app: &App| {
        app.world()
            .resource::<ScreenState>()
            .0
            .guide
            .as_ref()
            .and_then(|guide| guide.card.clone())
    };
    assert_eq!(card(&app).as_deref(), Some("kale"));
    press(&mut app, KeyCode::Escape);
    assert!(app.world().resource::<ScreenState>().0.guide.is_none());
    assert!(app.world().resource::<GardenState>().0 == before);
}

#[test]
fn space_ends_one_day_per_press() {
    let mut app = game(None);
    // a press ends the day and the quiet days after it, so ten presses leave the garden that ten
    // ends of day leave
    let mut ten_ends = app.world().resource::<GardenState>().0.clone();
    for _ in 0..10 {
        apply(&mut ten_ends, Verb::EndDay);
    }

    // Space goes down on every tenth frame and stays down for five, so 100 updates hold ten
    // presses, and a held key mustn't end a day per frame
    for frame in 0..100 {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.clear();
        match frame % 10 {
            0 => keys.press(KeyCode::Space),
            5 => keys.release(KeyCode::Space),
            _ => {}
        }
        app.update();
    }

    assert!(app.world().resource::<GardenState>().0 == ten_ends);
}

#[test]
fn every_verb_saves_the_garden_and_the_next_launch_continues_it() {
    let save = std::env::temp_dir().join(format!("agv-game-{}.json", std::process::id()));
    let broken = PathBuf::from(format!("{}.broken", save.display()));
    for stale in [&save, &broken] {
        let _ = std::fs::remove_file(stale);
    }
    let garden = |app: &App| app.world().resource::<GardenState>().0.clone();
    let mut app = game(Some(save.clone()));
    assert!(!save.exists(), "a new garden waits for a verb to save");
    // the plan accepted, the plan page left and two days ended
    for key in [
        KeyCode::Enter,
        KeyCode::Enter,
        KeyCode::Space,
        KeyCode::Space,
    ] {
        press(&mut app, key);
    }
    let played = garden(&app);
    assert!(played.day > 1);
    assert!(garden(&game(Some(save.clone()))) == played);
    // a file that doesn't restore is set aside, and a new garden starts
    std::fs::write(&save, "not a garden").expect("the temporary folder takes a file");
    let fresh = garden(&game(Some(save.clone())));
    assert!(fresh == Garden::amherst().expect("Amherst and the shipped tables load"));
    assert!(!save.exists());
    assert_eq!(
        std::fs::read_to_string(&broken).ok().as_deref(),
        Some("not a garden")
    );
    for done in [&save, &broken] {
        let _ = std::fs::remove_file(done);
    }
}
