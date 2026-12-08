//! The game with no window and no renderer: `MinimalPlugins` and `PlayPlugin`. The test plays
//! the part of Bevy's `InputPlugin` and writes the key state the game reads

use app::script::keys_for;
use app::{GardenState, Page, PlayPlugin, Screen};
use bevy::prelude::*;
use rules::bots::caretaker;
use rules::{Outcome, Verb, apply};

fn game() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, PlayPlugin))
        .init_resource::<ButtonInput<KeyCode>>();
    app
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
    let mut app = game();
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
            press(&mut app, *key);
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
    assert!(rules_garden.reports[0].outcomes.len() > 6);
    // the screen followed the rules to the boundary
    let screen = app.world().resource::<Screen>();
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
    let mut app = game();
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
            .resource::<Screen>()
            .guide
            .as_ref()
            .and_then(|guide| guide.card.clone())
    };
    assert_eq!(card(&app).as_deref(), Some("kale"));
    press(&mut app, KeyCode::Escape);
    assert!(app.world().resource::<Screen>().guide.is_none());
    assert!(app.world().resource::<GardenState>().0 == before);
}

#[test]
fn space_ends_one_day_per_press() {
    let mut app = game();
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
