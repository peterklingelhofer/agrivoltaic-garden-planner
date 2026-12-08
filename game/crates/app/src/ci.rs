//! The CI run's scripts, under the `ci` feature. `ci/screenshot.ron` sends a script's name as a
//! custom event, and the Caretaker plays through the keys to the frame it names

use bevy::dev_tools::ci_testing::CiTestingCustomEvent;
use bevy::prelude::*;

use crate::{GardenState, Play, ScreenState, script};

pub struct ScriptPlugin;

impl Plugin for ScriptPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, run_scripts.in_set(Play));
    }
}

fn run_scripts(
    mut events: MessageReader<CiTestingCustomEvent>,
    mut garden: ResMut<GardenState>,
    mut screen: ResMut<ScreenState>,
) {
    for event in events.read() {
        info!("Running the {} script", event.0);
        script::run(&event.0, &mut garden.0, &mut screen.0);
    }
}
