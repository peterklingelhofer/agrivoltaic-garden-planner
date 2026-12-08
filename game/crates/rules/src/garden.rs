//! The garden as a plain value: a place, six beds to start and up to nine, eight beside the row,
//! and one panel row over the years the place had (DESIGN.md 4.1).
//!
//! A season is one measured year, chosen as `simulation::year` chooses it for the store's random
//! year, and its days run 1 to 365 from 1 January. A season starts between seasons, on the morning
//! of its first day, where the row can move and the plan can be accepted

#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use agv_agro::clock::{SeasonAnchors, season_anchors};
use agv_agro::place::Place;
#[cfg(not(target_arch = "wasm32"))]
use agv_agro::place::load_place;
#[cfg(not(target_arch = "wasm32"))]
use agv_agro::simulation::code_of;
use agv_agro::simulation::{SeasonYear, choose_year, measured_season_year, typical_year, unit};
use agv_agro::site::DEFAULT_FROST_PERCENTILE;
use agv_agro::stages::is_perennial;
use agv_agro::types::{
    Bed, BedLight, Crop, GardenPlot, GroundCover, Irrigation, IrrigationMethod, OutcomeKind,
    Planting, PlantingOutcome, SeasonRecord, SeasonReport, SoilProfile, Vec2M, YearChoice,
};
use agv_agro::water::BalanceDay;
use serde::{Deserialize, Serialize};

use crate::barrel::{Barrel, liters_for};
use crate::day::{Event, Need, needs_of, winter};
use crate::footprint::Footprint;
use crate::library::{GameError, Library};
use crate::light::{PanelRow, Tiles, bed_light};
use crate::plan::{Plan, plan_for};
use crate::water::{balance_options, watering_mm};
use crate::weather::SeasonWeather;
use crate::worth::weighed_apart;

/// Days from one season boundary to the next
pub const DAYS_PER_SEASON: u32 = agv_agro::clock::DAYS_PER_YEAR;

/// The year a season runs on, the store's random measured year
pub const SEASON_YEAR: YearChoice = YearChoice::Random;

/// The third integer of the season's year draw, `unit(seed, season, 11)` as `src/state/store.ts`
/// draws it
const YEAR_DRAW: i32 = 11;

/// Module columns in a new garden's row, two modules up the slope as the example garden stacks
/// them
pub const ROW_MODULE_COLUMNS: u32 = 6;

/// The fewest module columns the row can have, which the down arrow stops at, a design figure with
/// no source
pub const ROW_COLUMNS_MIN: u32 = 2;

/// The most module columns the row can have, which the up arrow stops at, a design figure with no
/// source
pub const ROW_COLUMNS_MAX: u32 = 10;

/// The most beds a plot holds, the digit keys' limit. The row holds the plot to eight beside it:
/// at two module columns it's still over 2.2 m long and the middle band's gaps are 0.5 m, so it
/// always stands over one of the band's three spots, and B builds on the other two at most
/// (`Garden::full_beside_the_row`)
pub const MAX_BEDS: usize = 9;

/// The beds' west edges, three columns of 3.0 m beds with 0.5 m between them
const BED_XS: [f64; 3] = [1.0, 4.5, 8.0];

/// The middle band's south edge, which centers its beds on the plot's middle, the row's own line.
/// A bed is built there only where the row doesn't stand
const MIDDLE_BAND_Y: f64 = 4.4;

/// One planting through its season
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GamePlanting {
    /// The planner's planting: its id, crop, dates and count
    pub planting: Planting,
    /// The day of the season it was sown, under cover or in the bed
    pub sown_day: u32,
    /// The day it goes into the bed: its sowing day for a crop sown in place, and the end of its
    /// raising days for one started indoors
    pub set_out_day: u32,
    /// The seasons it stood in its bed before this one: 0 in the season it went in, and one more
    /// for each season a perennial stands on. Its sowing days stay its first season's
    pub seasons_stood: u32,
    /// Degree-days gathered since the day its catalog figure counts from
    pub gdd: f64,
    /// Its heat is in and its harvest window has opened
    pub ready: bool,
    /// The day's light the bed gave it while it stood, summed, in mol/m2
    pub light_mol_m2: f64,
    /// A morning when its bed needed water passed without any, which makes it an unirrigated
    /// planting to the drought penalty
    pub thirsty: bool,
    /// How its season ended, `None` while it stands
    pub outcome: Option<PlantingOutcome>,
    /// The day it ended on: picked or refused that morning, or picked, frosted or left unripe at
    /// that day's close. `None` while it stands
    pub ended_on: Option<u32>,
    /// The harvest's weight in kilograms, set as its harvest ends (`day::kilograms`). `None` while
    /// it stands, for an end that brought nothing in, for a crop with no full-sun yield on record,
    /// and in a save from before harvests had a weight
    #[serde(default)]
    pub kg: Option<f64>,
}

impl GamePlanting {
    /// Standing in the bed on this day: set out and not yet ended. A perennial that stood on from
    /// an earlier season is in the bed from the first day
    pub fn in_ground(&self, day: u32) -> bool {
        self.outcome.is_none() && (self.seasons_stood > 0 || self.set_out_day <= day)
    }
}

/// The planner's watering for a method, as `irrigationOf` in `src/types/garden.ts` makes it: water
/// to count on and the planner's default depth for any method but `none`
pub(crate) fn irrigation_of(method: IrrigationMethod) -> Irrigation {
    let available = method != IrrigationMethod::None;
    Irrigation {
        method,
        available,
        applied_mm_per_year: if available { 180.0 } else { 0.0 },
    }
}

/// A bed of soil and what grows in it this season
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GameBed {
    pub id: String,
    pub label: String,
    pub footprint: Footprint,
    pub soil: SoilProfile,
    /// Watered by hand, `hand`, or on drip from the barrel, `drip`, which the planner's plot and
    /// the drought penalty read as the planner's own
    pub irrigation: Irrigation,
    /// The season's year under the row where it stands now
    pub light: BedLight,
    /// This season's plantings in the order they went in, the ended ones kept with their
    /// outcomes. A perennial standing on from an earlier season is first, and its season's harvest
    /// ends as a record of its own, with the plant standing on behind it
    pub plantings: Vec<GamePlanting>,
    /// The balance's days so far this season, one a day
    pub water: Vec<BalanceDay>,
    /// Water given this morning, which lands in today's balance
    pub watered_mm: f64,
    /// The morning the bed last came free, which a Plant need counts from
    pub free_since: u32,
    /// Crops of this season's plan already sown here or refused, which the accepted plan doesn't
    /// sow again
    pub tried: Vec<String>,
}

impl GameBed {
    /// The planting that hasn't ended, under cover or in the bed. A bed holds one at a time
    pub fn standing(&self) -> Option<&GamePlanting> {
        self.plantings
            .iter()
            .find(|planting| planting.outcome.is_none())
    }

    pub(crate) fn standing_mut(&mut self) -> Option<&mut GamePlanting> {
        self.plantings
            .iter_mut()
            .find(|planting| planting.outcome.is_none())
    }

    pub fn is_empty(&self) -> bool {
        self.standing().is_none()
    }

    /// Whether this season's harvest is over for the planting standing in the bed: a perennial
    /// that was picked, or that its winter left nothing to bear, bears again next season. This
    /// season's record of it has ended, and the plant stands on under the same id
    pub(crate) fn harvest_over(&self) -> bool {
        self.standing().is_some_and(|standing| {
            self.plantings.iter().any(|planting| {
                planting.outcome.is_some() && planting.planting.id == standing.planting.id
            })
        })
    }

    /// Whether the bed has water to give, as `irrigationOf` reads a method: any but `none`
    pub fn irrigated(&self) -> bool {
        self.irrigation.available && self.irrigation.method != IrrigationMethod::None
    }

    /// Drip is laid on the bed, so the barrel waters it each morning it wants water
    pub fn drip(&self) -> bool {
        self.irrigation.method == IrrigationMethod::Drip
    }

    /// The bed's label, with "on drip" after it where drip is laid, as the plan and the bed rows
    /// name it: "Bed 3" or "Bed 3 on drip"
    pub fn name(&self) -> String {
        if self.drip() {
            format!("{} on drip", self.label)
        } else {
            self.label.clone()
        }
    }
}

/// Everything the game knows. A plain value, so a bot or a replay can clone it and compare it
#[derive(Debug, Clone, PartialEq)]
pub struct Garden {
    pub place: Place,
    pub library: Library,
    /// What every draw is seeded from, `code_of(site.id) as u32` as the planner seeds a garden
    pub seed: u32,
    /// Counted from 1
    pub season: u32,
    /// The day of the season the player is on, 1 to 365
    pub day: u32,
    pub year: SeasonYear,
    pub weather: SeasonWeather,
    /// The ground the beds and the row sit on, its southwest corner at the origin
    pub plot: Footprint,
    pub beds: Vec<GameBed>,
    pub row: PanelRow,
    /// The typical year's tiles under the row, which the plan reads
    pub typical_tiles: Tiles,
    /// This season's year's tiles under the row, which the beds read
    pub season_tiles: Tiles,
    /// What stood in each bed in earlier seasons, the ground's memory
    pub history: Vec<SeasonRecord>,
    /// Every season's report, newest last
    pub reports: Vec<SeasonReport>,
    pub plan: Plan,
    /// The plan was accepted for this season, so its crops go in on their sowing days
    pub accepted: bool,
    /// The morning of a season's first day, before it has run: the row can move and the plan
    /// can be accepted
    pub between_seasons: bool,
    /// This morning's needs, `day::needs_of` the garden as it stands
    pub needs: Vec<Need>,
    /// The minutes this season's work has taken so far, `labor::minutes` of each verb that did its
    /// work in a bed, between seasons included, and of the plan's sowings and the garden's own
    /// picks. A tally, with no budget to spend
    pub labor_minutes: f64,
    /// The minutes of the last season to close, which its close says, kept apart from the running
    /// tally since the next season starts that from zero. `None` before the first close, and where
    /// the last season closed before the garden kept the tally
    pub closed_labor_minutes: Option<f64>,
    /// The kilograms the last season to close brought in, `harvest_kg` as it closed, which its
    /// close says. `None` before the first close, where none of its harvests had a weight, and
    /// where it closed before harvests had one
    pub closed_harvest_kg: Option<f64>,
    /// The kilograms of `closed_harvest_kg` its close weighed apart, grain, pulses, seed and dried
    /// herb (`worth::weighed_apart`), `grain_kg` as the season closed. `None` where none of them
    /// had a weight, and where it closed before the close weighed them apart
    pub closed_grain_kg: Option<f64>,
    /// The rain barrel at the row's low edge: each day's rain on the row fills it, and the water
    /// verb draws on it. It carries from one season into the next
    pub barrel: Barrel,
}

/// Amherst, Massachusetts, the example garden's site, from `game/assets/places/amherst`
#[cfg(not(target_arch = "wasm32"))]
pub fn amherst_place() -> Result<Place, GameError> {
    Ok(load_place(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/places/amherst"),
    )?)
}

impl Garden {
    /// A new garden on Amherst, seeded as the planner seeds a garden on that site
    #[cfg(not(target_arch = "wasm32"))]
    pub fn amherst() -> Result<Garden, GameError> {
        let place = amherst_place()?;
        let seed = code_of(&place.site.id) as u32;
        Garden::new(place, Library::shipped()?, seed)
    }

    /// The first season's morning on a plot of 12 by 10 m: six beds of 3 by 1.2 m, three each side
    /// of one row of the example garden's array running across the middle, over the west and
    /// middle columns of beds
    pub fn new(place: Place, library: Library, seed: u32) -> Result<Garden, GameError> {
        let plot = Footprint {
            x: 0.0,
            y: 0.0,
            width: 12.0,
            length: 10.0,
        };
        let row = first_row(&plot, &library)?;
        let typical_tiles = Tiles::of(&typical_year(&place.site, &place.typical), &row.tile);
        let year = season_year(&place, seed, 1);
        let season_tiles = Tiles::of(&year, &row.tile);
        let soil = place.site.soil;
        let beds = [1.5, 7.3]
            .into_iter()
            .flat_map(|y| BED_XS.map(|x| bed_at(x, y)))
            .enumerate()
            .map(|(index, footprint)| new_bed(index, footprint, soil, &season_tiles, &row))
            .collect();
        let mut garden = Garden {
            weather: SeasonWeather::of(&year),
            year,
            season_tiles,
            typical_tiles,
            place,
            library,
            seed,
            season: 1,
            day: 1,
            plot,
            beds,
            row,
            history: Vec::new(),
            reports: Vec::new(),
            plan: Plan {
                season: 1,
                beds: Vec::new(),
            },
            accepted: false,
            between_seasons: true,
            needs: Vec::new(),
            labor_minutes: 0.0,
            closed_labor_minutes: None,
            closed_harvest_kg: None,
            closed_grain_kg: None,
            barrel: Barrel::default(),
        };
        garden.plan = plan_for(&garden);
        garden.needs = needs_of(&garden);
        Ok(garden)
    }

    /// The year season `season` runs on, its light on the beds, each bed cleared of what ended, the
    /// winter met by each perennial standing on, and the plan on offer. The closing season's
    /// minutes and kilograms, which its report was written beside, are kept as the last close's,
    /// and the new season's tally starts from zero
    pub(crate) fn open_season(&mut self, season: u32, events: &mut Vec<Event>) {
        self.closed_labor_minutes = Some(std::mem::take(&mut self.labor_minutes));
        // before the ended plantings are cleared away, since their weights are the season's
        self.closed_harvest_kg = self.harvest_kg();
        self.closed_grain_kg = self.grain_kg();
        self.season = season;
        self.day = 1;
        self.year = season_year(&self.place, self.seed, season);
        self.weather = SeasonWeather::of(&self.year);
        self.season_tiles = Tiles::of(&self.year, &self.row.tile);
        for bed in &mut self.beds {
            bed.plantings.retain(|planting| planting.outcome.is_none());
            bed.water.clear();
            bed.watered_mm = 0.0;
            bed.free_since = 1;
            bed.tried.clear();
        }
        // the beds' light before the winter, since a perennial's picking window reads it, and the
        // plan after it, since a perennial the cold killed leaves its bed free
        self.light_beds();
        winter(self, events);
        self.plan = plan_for(self);
        self.accepted = false;
        self.between_seasons = true;
        self.needs = needs_of(self);
    }

    /// Each bed's light rebuilt from this season's tiles where the row stands, and the plan
    /// rebuilt from the typical year's
    pub(crate) fn relight(&mut self) {
        self.light_beds();
        self.replan();
    }

    /// The plan rebuilt for the beds as they stand now, each bed's chosen first crop kept where the
    /// new plan still offers it for that bed, and dropped where it doesn't
    pub(crate) fn replan(&mut self) {
        let plan = plan_for(self);
        let before = std::mem::replace(&mut self.plan, plan);
        for (bed, before) in self.plan.beds.iter_mut().zip(&before.beds) {
            if let Some(first) = before.offers.first().filter(|_| before.chosen) {
                bed.choose(&first.crop_id);
            }
        }
    }

    /// Each bed's light rebuilt from this season's tiles where the row stands
    fn light_beds(&mut self) {
        for index in 0..self.beds.len() {
            let shares = self.row.shares(&self.beds[index].footprint);
            let bed = &mut self.beds[index];
            bed.light = bed_light(&bed.id, &self.season_tiles, shares);
        }
    }

    /// Where the next bed goes: the first ground on the middle band, west to east, with no bed on
    /// it and no row over it. `None` where the plot holds `MAX_BEDS` or the row stands over all the
    /// ground left
    pub fn next_bed(&self) -> Option<Footprint> {
        if self.beds.len() >= MAX_BEDS {
            return None;
        }
        self.open_spots()
            .find(|spot| !self.row.footprint.overlaps(spot))
    }

    /// Whether the plot holds no more beds beside the row: one spot of the middle band at most has
    /// no bed, and the row always stands over one (`MAX_BEDS`), so no move or length frees ground
    /// for another
    pub fn full_beside_the_row(&self) -> bool {
        self.open_spots().count() <= 1
    }

    /// The middle band's spots with no bed on them, west to east, the row's included
    fn open_spots(&self) -> impl Iterator<Item = Footprint> + '_ {
        BED_XS
            .into_iter()
            .map(|x| bed_at(x, MIDDLE_BAND_Y))
            .filter(|spot| !self.beds.iter().any(|bed| bed.footprint.overlaps(spot)))
    }

    /// A new bed on this ground, numbered after the others, as `Garden::new` makes the first six:
    /// its light from this season's tiles where the row stands, the place's soil, watered by hand.
    /// The plan is rebuilt to offer it crops. Returns its index
    pub(crate) fn build_bed(&mut self, footprint: Footprint) -> usize {
        let index = self.beds.len();
        let soil = self.place.site.soil;
        let bed = new_bed(index, footprint, soil, &self.season_tiles, &self.row);
        self.beds.push(bed);
        self.replan();
        index
    }

    /// The kilograms this season's harvests have brought in so far, each harvest's weight summed
    /// from the plantings the beds keep until the next season starts. `None` until a harvest has
    /// a weight, so a season of crops with no full-sun yield on record has none
    pub fn harvest_kg(&self) -> Option<f64> {
        self.weighed(|_| true)
    }

    /// The kilograms of this season's harvests so far that the close weighs apart from the
    /// vegetables and fruit, grain, pulses, seed and dried herb (`worth::weighed_apart`), summed in
    /// the order `harvest_kg` sums them. `None` until one of them has a weight
    pub fn grain_kg(&self) -> Option<f64> {
        self.weighed(|crop_id| self.library.crop(crop_id).is_some_and(weighed_apart))
    }

    /// The weights of this season's plantings whose crop `counted` takes, summed bed by bed and
    /// planting by planting
    fn weighed(&self, counted: impl Fn(&str) -> bool) -> Option<f64> {
        self.beds
            .iter()
            .flat_map(|bed| &bed.plantings)
            .filter(|planting| counted(&planting.planting.crop_id))
            .filter_map(|planting| planting.kg)
            .reduce(|total, kg| total + kg)
    }

    /// What watering a bed takes this morning: the depth `watering_mm` gives the crop standing in
    /// it, or the reference crop where none stands, and that depth over the bed in liters, which
    /// the barrel gives
    pub fn watering(&self, index: usize) -> (f64, f64) {
        let bed = &self.beds[index];
        let crop = bed
            .standing()
            .and_then(|planting| self.library.crop(&planting.planting.crop_id));
        let mm = watering_mm(&balance_options(&bed.soil, crop));
        (mm, liters_for(mm, bed.footprint.area()))
    }

    /// The season's frost pair and threshold on this year's site, at the planner's default 20
    /// percent level, the year's own two dates
    pub fn anchors(&self) -> SeasonAnchors {
        season_anchors(&self.year.site, DEFAULT_FROST_PERCENTILE)
    }

    /// The bed as the planner's `Bed`, with the plantings standing in it. `irrigated` sets the
    /// irrigation the drought penalty reads
    pub fn planner_bed(&self, index: usize, irrigated: bool) -> Bed {
        let bed = &self.beds[index];
        Bed {
            id: bed.id.clone(),
            label: bed.label.clone(),
            footprint: bed.footprint.polygon(),
            area_m2: bed.footprint.area(),
            soil: bed.soil,
            irrigation: Irrigation {
                available: bed.irrigation.available && irrigated,
                ..bed.irrigation
            },
            // `makeBed`'s raised height, which no rule here reads
            raised_height_m: 0.35,
            modifiers: Vec::new(),
            water_harvesting: Vec::new(),
            plantings: bed
                .standing()
                .map(|planting| vec![planting.planting.clone()])
                .unwrap_or_default(),
        }
    }

    /// The garden as the planner's plot: its beds and the row's array on grass
    pub fn planner_plot(&self) -> GardenPlot {
        GardenPlot {
            id: "game-plot".to_owned(),
            site_id: self.place.site.id.clone(),
            label: self.place.site.label.clone(),
            boundary: self.plot.polygon(),
            north_offset_deg: 0.0,
            origin_offset_m: Vec2M { x_m: 0.0, y_m: 0.0 },
            beds: (0..self.beds.len())
                .map(|index| self.planner_bed(index, true))
                .collect(),
            arrays: vec![self.row.array.clone()],
            obstructions: Vec::new(),
            ground_cover: GroundCover::DEFAULT,
        }
    }

    /// The bed's one word this morning (DESIGN.md 4.1), one of eight. While a planting stands in
    /// it: ready (ripe, its harvest window open), thirsty (the bed wants water this morning), sown
    /// (under cover, or sown this morning), standing (a perennial that isn't ripe) or growing, in
    /// that order. Once none does, by how the last one ended: frosted, done (picked, too dark to
    /// crop or unripe at the year's end), or empty (nothing sown yet, a sowing refused, or a
    /// perennial its winter killed)
    pub fn status_word(&self, bed: usize) -> &'static str {
        let this = &self.beds[bed];
        let perennial = |planting: &GamePlanting| {
            self.library
                .crop(&planting.planting.crop_id)
                .is_some_and(is_perennial)
        };
        match this.standing() {
            Some(planting) if planting.ready => "ready",
            Some(_) if self.needs.contains(&Need::Water { bed }) => "thirsty",
            Some(planting)
                if !planting.in_ground(self.day)
                    || (planting.seasons_stood == 0 && planting.sown_day == self.day) =>
            {
                "sown"
            }
            Some(planting) if perennial(planting) => "standing",
            Some(_) => "growing",
            None => match this
                .plantings
                .last()
                .and_then(|planting| planting.outcome.as_ref())
                .map(|outcome| outcome.kind)
            {
                Some(OutcomeKind::Frosted) => "frosted",
                Some(OutcomeKind::Harvested | OutcomeKind::TooDark | OutcomeKind::Unripe) => "done",
                _ => "empty",
            },
        }
    }

    /// The plan's line for a bed something stands in, which the plan offers nothing: what stands
    /// and which of its seasons this is, as in "Bed 3: strawberry stands, its second season".
    /// `None` where nothing stands
    pub fn standing_line(&self, bed: usize) -> Option<String> {
        let this = self.beds.get(bed)?;
        let planting = this.standing()?;
        let id = planting.planting.crop_id.as_str();
        Some(format!(
            "{}: {} stands, its {} season",
            this.name(),
            self.library.crop(id).map_or(id, Crop::label),
            ordinal(planting.seasons_stood + 1),
        ))
    }

    /// The row's module columns, which the up and down arrows change between seasons
    pub fn row_columns(&self) -> u32 {
        self.row.array.geometry.modules_per_row
    }

    /// The row with this many module columns, its west edge where it stands, as a new garden's
    /// row is built
    pub fn resized_row(&self, columns: u32) -> Result<PanelRow, GameError> {
        row_of(&self.plot, &self.library, columns, self.row.footprint.x)
    }

    /// Where the row's west edge can stand and keep the row on the plot, the west end first
    pub fn row_span(&self) -> (f64, f64) {
        (
            self.plot.x,
            self.plot.x + self.plot.width - self.row.footprint.width,
        )
    }

    /// The crops whose field guide cards this garden has earned, one card a crop at its first
    /// harvest here, in first-harvest order: the history's harvests season by season, then this
    /// season's, a day's harvests in bed order. The history keeps a season's records in the order
    /// its plantings ended, so the order holds across the boundary
    pub fn unlocked_cards(&self) -> Vec<&str> {
        let mut cards: Vec<&str> = Vec::new();
        let earlier = self
            .history
            .iter()
            .filter(|record| record.harvested)
            .map(|record| record.crop_id.as_str());
        let this_season = self
            .harvests_this_season()
            .into_iter()
            .map(|(_, crop)| crop);
        for crop in earlier.chain(this_season) {
            if !cards.contains(&crop) {
                cards.push(crop);
            }
        }
        cards
    }

    /// This season's harvests as the day each ended and its crop, by day, a day's in bed order
    fn harvests_this_season(&self) -> Vec<(u32, &str)> {
        let mut harvests: Vec<(u32, usize, &str)> = self
            .beds
            .iter()
            .enumerate()
            .flat_map(|(index, bed)| {
                bed.plantings.iter().filter_map(move |planting| {
                    let harvested = planting
                        .outcome
                        .as_ref()
                        .is_some_and(|outcome| outcome.kind == OutcomeKind::Harvested);
                    harvested.then(|| {
                        (
                            planting.ended_on.unwrap_or(DAYS_PER_SEASON),
                            index,
                            planting.planting.crop_id.as_str(),
                        )
                    })
                })
            })
            .collect();
        harvests.sort_by_key(|&(day, index, _)| (day, index));
        harvests
            .into_iter()
            .map(|(day, _, crop)| (day, crop))
            .collect()
    }

    /// The crops first harvested in this garden on `day` of this season, whose cards the next
    /// morning announces
    pub(crate) fn first_harvested_on(&self, day: u32) -> Vec<String> {
        let mut known: Vec<&str> = self
            .history
            .iter()
            .filter(|record| record.harvested)
            .map(|record| record.crop_id.as_str())
            .collect();
        let mut earned = Vec::new();
        for (ended, crop) in self.harvests_this_season() {
            if ended > day {
                break;
            }
            if !known.contains(&crop) {
                known.push(crop);
                if ended == day {
                    earned.push(crop.to_owned());
                }
            }
        }
        earned
    }
}

/// "second" or "12th": the word up to ninth, and the figure from 10th on
fn ordinal(number: u32) -> String {
    const WORDS: [&str; 9] = [
        "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth",
    ];
    if let Some(word) = number
        .checked_sub(1)
        .and_then(|index| WORDS.get(index as usize))
    {
        return (*word).to_owned();
    }
    let suffix = match (number % 10, number % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{number}{suffix}")
}

/// A bed's ground of 3.0 by 1.2 m, its southwest corner at `(x, y)`
fn bed_at(x: f64, y: f64) -> Footprint {
    Footprint {
        x,
        y,
        width: 3.0,
        length: 1.2,
    }
}

/// The bed at `index` in `Garden::beds`, "Bed 1" for the first, with nothing in it, its light
/// from the tiles where the row stands, and watered by hand until drip is laid on it
fn new_bed(
    index: usize,
    footprint: Footprint,
    soil: SoilProfile,
    tiles: &Tiles,
    row: &PanelRow,
) -> GameBed {
    let id = format!("bed-{}", index + 1);
    let light = bed_light(&id, tiles, row.shares(&footprint));
    GameBed {
        id,
        label: format!("Bed {}", index + 1),
        footprint,
        soil,
        irrigation: irrigation_of(IrrigationMethod::Hand),
        light,
        plantings: Vec::new(),
        water: Vec::new(),
        watered_mm: 0.0,
        free_since: 1,
        tried: Vec::new(),
    }
}

/// The example garden's array as the row across the middle of the plot, its west edge 1 m east of
/// the plot's corner, where a new garden puts it
pub(crate) fn first_row(plot: &Footprint, library: &Library) -> Result<PanelRow, GameError> {
    row_of(plot, library, ROW_MODULE_COLUMNS, 1.0)
}

/// The example garden's array as a row of `columns` module columns across the middle of the plot,
/// its west edge `x_m` east of the plot's corner
pub(crate) fn row_of(
    plot: &Footprint,
    library: &Library,
    columns: u32,
    x_m: f64,
) -> Result<PanelRow, GameError> {
    let mut row = PanelRow::from_example(&library.example_array, columns, x_m, 0.0)?;
    row.footprint.y = (plot.length - row.footprint.length) / 2.0;
    row.array.geometry.origin_m = Vec2M {
        x_m: row.footprint.x + row.footprint.width / 2.0,
        y_m: row.footprint.y + row.footprint.length / 2.0,
    };
    Ok(row)
}

/// The year a season runs on: one of the place's measured years, drawn by `choose_year` on
/// `unit(seed, season, 11)` as the store draws a season's year
pub(crate) fn season_year(place: &Place, seed: u32, season: u32) -> SeasonYear {
    let typical = typical_year(&place.site, &place.typical);
    let measured: Vec<SeasonYear> = place
        .years
        .iter()
        .map(|(year, weather)| measured_season_year(&place.site, *year, weather))
        .collect();
    let draw = unit(seed as i32, season as i32, YEAR_DRAW);
    choose_year(SEASON_YEAR, &typical, &measured, draw).clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verbs::{Outcome, Verb, apply};
    use agv_agro::energy::observer_for;

    fn garden() -> Garden {
        Garden::amherst().expect("Amherst and the shipped tables load")
    }

    #[test]
    fn the_plot_holds_six_beds_and_a_row_apart() {
        let garden = garden();
        assert_eq!(garden.beds.len(), 6);
        let mut parts: Vec<&Footprint> = garden.beds.iter().map(|bed| &bed.footprint).collect();
        parts.push(&garden.row.footprint);
        for (index, part) in parts.iter().enumerate() {
            assert!(garden.plot.contains(part), "{part:?} lies off the plot");
            for other in &parts[index + 1..] {
                assert!(!part.overlaps(other), "{part:?} overlaps {other:?}");
            }
        }
        // the row's front strip is south of it and its back strip north, over the west and
        // middle columns, and the east column stands in open sky
        let shares: Vec<_> = garden
            .beds
            .iter()
            .map(|bed| garden.row.shares(&bed.footprint))
            .collect();
        assert_eq!(shares[0].front, 1.0);
        assert_eq!(shares[3].back, 1.0);
        assert_eq!(shares[2].open(), 1.0);
        assert_eq!(shares[5].open(), 1.0);
    }

    #[test]
    fn the_strip_behind_the_row_is_the_darker_one() {
        let garden = garden();
        let tiles = &garden.season_tiles;
        assert!(tiles.back.shade_fraction > tiles.front.shade_fraction);
        assert!(tiles.front.shade_fraction > tiles.open.shade_fraction);
        // behind a south-facing row the winter sun is low and across the row all day
        assert!(tiles.back.monthly_shade_fraction[0] > tiles.back.monthly_shade_fraction[6]);
    }

    #[test]
    fn a_season_is_one_measured_year_drawn_as_the_store_draws_it() {
        let garden = garden();
        let draw = unit(garden.seed as i32, 1, YEAR_DRAW);
        let index = (draw * garden.place.years.len() as f64).floor() as usize;
        assert_eq!(garden.year.summary.year, Some(garden.place.years[index].0));
        assert_eq!(garden.seed, code_of(&garden.place.site.id) as u32);
        assert_eq!(garden.day, 1);
        assert!(garden.between_seasons);
    }

    #[test]
    fn the_season_closes_after_its_365th_day() {
        let mut garden = garden();
        garden.day = DAYS_PER_SEASON;
        garden.between_seasons = false;
        match apply(&mut garden, Verb::EndDay) {
            Outcome::Season(boundary) => assert_eq!(boundary.report.season, 1),
            other => panic!("the year's last day should close the season, and gave {other:?}"),
        }
        assert_eq!((garden.season, garden.day), (2, 1));
        assert!(garden.between_seasons);
        assert_eq!(garden.plan.season, 2);
    }

    /// The plan's first offer for a bed, sown and then ended on `day` as `kind`, its crop renamed so
    /// a test can name any crop
    fn ended(
        garden: &Garden,
        bed: usize,
        crop_id: &str,
        kind: OutcomeKind,
        day: u32,
    ) -> GamePlanting {
        let offer = garden.plan.beds[bed].offers[0].clone();
        let Ok(crate::day::Sowing::Sown(mut planting)) =
            crate::day::sow(garden, bed, &offer, offer.sow_day as u32)
        else {
            panic!("the plan's first offer for bed {bed} sows");
        };
        planting.planting.crop_id = crop_id.to_owned();
        planting.outcome = Some(agv_agro::simulation::outcome_of(
            &garden.planner_bed(bed, true),
            &planting.planting,
            kind,
            String::new(),
        ));
        planting.ended_on = Some(day);
        planting
    }

    #[test]
    fn the_cards_unlock_in_first_harvest_order_and_keep_it_across_the_boundary() {
        let mut garden = garden();
        // this season: kale again on day 100, barley on day 120 in bed 5 and bok choy on day 120
        // in bed 2, so the day's two go in bed order, and a frosted tomato, which earns nothing
        let plantings = [
            (0, "kale", OutcomeKind::Harvested, 100),
            (4, "barley", OutcomeKind::Harvested, 120),
            (1, "bok-choy", OutcomeKind::Harvested, 120),
            (2, "tomato", OutcomeKind::Frosted, 90),
        ]
        .map(|(bed, crop, kind, day)| (bed, ended(&garden, bed, crop, kind, day)));
        for (bed, planting) in plantings {
            garden.beds[bed].plantings.push(planting);
        }
        let record = |season, bed: &str, crop: &str, harvested| SeasonRecord {
            season,
            year: Some(2022),
            bed_id: bed.to_owned(),
            crop_id: crop.to_owned(),
            harvested,
        };
        garden.season = 3;
        garden.history = vec![
            record(1, "bed-2", "kale", true),
            record(1, "bed-1", "basil", false),
            record(1, "bed-3", "arugula", true),
            record(2, "bed-1", "arugula", true),
            record(2, "bed-4", "basil", true),
        ];
        let order = ["kale", "arugula", "basil", "bok-choy", "barley"];
        assert_eq!(garden.unlocked_cards(), order);
        assert_eq!(garden.first_harvested_on(120), ["bok-choy", "barley"]);
        assert!(garden.first_harvested_on(100).is_empty(), "kale is known");
        assert!(
            garden.first_harvested_on(90).is_empty(),
            "a frost earns no card"
        );

        // the season closes, and its records and the cards keep that order
        garden.day = DAYS_PER_SEASON;
        garden.between_seasons = false;
        let Outcome::Season(boundary) = apply(&mut garden, Verb::EndDay) else {
            panic!("the year's last day closes the season");
        };
        assert!(
            !boundary
                .events
                .iter()
                .any(|event| matches!(event, crate::day::Event::CardEarned { .. })),
            "nothing new was picked on the last day"
        );
        let season_three: Vec<&str> = garden
            .history
            .iter()
            .filter(|record| record.season == 3)
            .map(|record| record.crop_id.as_str())
            .collect();
        assert_eq!(season_three, ["tomato", "kale", "bok-choy", "barley"]);
        assert_eq!(garden.unlocked_cards(), order);
    }

    #[test]
    fn a_bed_reads_as_one_of_eight_words() {
        let mut garden = garden();
        assert!((0..6).all(|bed| garden.status_word(bed) == "empty"));
        // sown this morning, then growing, thirsty while it wants water, and ready once ripe,
        // which a want of water doesn't hide
        let offer = garden.plan.beds[0].offers[0].clone();
        let day = offer.sow_day as u32;
        let Ok(crate::day::Sowing::Sown(planting)) = crate::day::sow(&garden, 0, &offer, day)
        else {
            panic!("the plan's first offer for bed 1 sows");
        };
        garden.day = day;
        garden.between_seasons = false;
        garden.beds[0].plantings.push(planting);
        assert_eq!(garden.status_word(0), "sown");
        garden.day = day + 1;
        assert_eq!(garden.status_word(0), "growing");
        garden.needs = vec![Need::Water { bed: 0 }];
        assert_eq!(garden.status_word(0), "thirsty");
        assert_eq!(garden.status_word(1), "empty", "a need names its own bed");
        garden.beds[0].plantings[0].ready = true;
        assert_eq!(garden.status_word(0), "ready");
        // a seedling under cover reads as sown until it goes out
        garden.beds[0].plantings[0].ready = false;
        garden.beds[0].plantings[0].set_out_day = day + 30;
        garden.needs.clear();
        assert_eq!(garden.status_word(0), "sown");
        // a perennial that isn't ripe stands where an annual grows
        garden.beds[0].plantings[0].set_out_day = day;
        garden.beds[0].plantings[0].planting.crop_id = "strawberry".to_owned();
        assert_eq!(garden.status_word(0), "standing");
        // once nothing stands, the last planting's end decides
        for (kind, word) in [
            (OutcomeKind::Harvested, "done"),
            (OutcomeKind::TooDark, "done"),
            (OutcomeKind::Unripe, "done"),
            (OutcomeKind::Frosted, "frosted"),
            (OutcomeKind::Refused, "empty"),
            (OutcomeKind::Climate, "empty"),
        ] {
            garden.beds[0].plantings = vec![ended(&garden, 0, "arugula", kind, day + 40)];
            assert_eq!(garden.status_word(0), word, "{kind:?}");
        }
    }

    #[test]
    fn amherst_is_decomposed_with_its_twilight_hours_stamped_at_their_ends() {
        // G5's driver reads a decomposed year: the diffuse filled in and never above the global.
        // Open-Meteo stamps each hour at its end and the driver reads the sun in the middle of the
        // hour before the stamp. The sun is down there at about 250 hours a year that still held
        // light, about 0.06 percent of the year's global and none deeper than 5 degrees below the
        // horizon, which the driver adds to the open sky and leaves out of the light under the
        // row. Read at the stamps it would be about 300 hours and 0.2 percent
        let garden = garden();
        let observer = observer_for(&garden.place.site);
        let years = std::iter::once(&garden.place.typical)
            .chain(garden.place.years.iter().map(|(_, weather)| weather));
        for weather in years {
            let mut lit_without_diffuse = 0;
            let mut twilight_wh = 0.0;
            let mut total_wh = 0.0;
            for (hour, &instant) in weather.irradiance_instants().iter().enumerate() {
                let global = f64::from(weather.ghi_w_m2[hour]);
                let diffuse = f64::from(weather.dhi_w_m2[hour]);
                assert!(
                    diffuse <= global,
                    "hour {hour} has more diffuse than global"
                );
                assert!(global >= 0.0);
                if global > 0.0 && diffuse <= 0.0 {
                    lit_without_diffuse += 1;
                }
                total_wh += global;
                let sun = agv_sim::spa_position(instant, &observer);
                if global > 0.0 && sun.apparent_elevation_deg <= 0.0 {
                    assert!(
                        sun.apparent_elevation_deg > -5.0,
                        "light at night, hour {hour}"
                    );
                    twilight_wh += global;
                }
            }
            assert!(lit_without_diffuse <= 2);
            assert!(twilight_wh / total_wh < 0.001);
        }
    }
}
