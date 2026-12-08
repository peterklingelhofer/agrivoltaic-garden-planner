//! The season's year reduced to its days once, the way the planner's own functions bin them.
//!
//! The FAO-56 days come from `daily_weather_from_tmy`, on the site's clock. The temperatures come
//! from `daily_temperature`, the UTC days the planner's frost curve and degree-days are read on,
//! so a night the game calls a frost is one the year's own frost dates count. The light is G5's
//! UTC days. The rain is the year's hourly record summed on the same UTC days `normals_of_year`
//! bins it on, or the monthly normal spread over its days where the file carries no rain

use agv_agro::clock::DAYS_PER_YEAR;
use agv_agro::clock::day_label;
use agv_agro::simulation::SeasonYear;
use agv_agro::site::{DailyTemperature, daily_temperature};
use agv_agro::water::{
    DailyWeather, Et0Method, HourlySeries, daily_rainfall_from_normals, daily_weather_from_tmy,
    et0_method_for,
};
use agv_sim::coarse::{daily_months, daily_open_dli};

const HOURS_PER_DAY: usize = 24;

/// The year's days, each list indexed by the day of the season less one
#[derive(Debug, Clone, PartialEq)]
pub struct SeasonWeather {
    /// FAO-56's inputs, one a local day
    pub daily: Vec<DailyWeather>,
    /// Penman-Monteith where the year carries humidity and wind, as `et0_method_for` chooses
    pub method: Et0Method,
    pub temperature: DailyTemperature,
    pub rain_mm: Vec<f64>,
    /// Whether the rain is the year's own record or the thirty-year normal standing in for it
    pub rain_measured: bool,
    pub open_dli: Vec<f64>,
    /// The zero-based month of each day of `open_dli`
    pub months: Vec<usize>,
}

impl SeasonWeather {
    pub fn of(year: &SeasonYear) -> SeasonWeather {
        let weather = &year.weather;
        let series = HourlySeries::from(weather);
        let rain_mm = match &weather.precip_mm {
            Some(precip) => {
                let mut days = vec![0.0; DAYS_PER_YEAR as usize];
                for (hour, value) in precip.iter().enumerate() {
                    let day = (hour / HOURS_PER_DAY).min(days.len() - 1);
                    days[day] += f64::from(*value);
                }
                days
            }
            None => daily_rainfall_from_normals(&year.site.normals.monthly_precip_mm),
        };
        SeasonWeather {
            daily: daily_weather_from_tmy(
                &series,
                year.site.location.latitude_deg,
                year.site.elevation_m,
            ),
            method: et0_method_for(&series).method,
            temperature: daily_temperature(weather),
            rain_mm,
            rain_measured: weather.precip_mm.is_some(),
            open_dli: daily_open_dli(&weather.utc_millis, &weather.ghi_w_m2),
            months: daily_months(&weather.utc_millis),
        }
    }

    /// The day's lowest temperature, the night before its morning, `None` past the year
    pub fn low_c(&self, day: u32) -> Option<f64> {
        let index = day.checked_sub(1)? as usize;
        self.temperature.min_c.get(index).map(|&low| f64::from(low))
    }

    /// The day's three facts for the morning line
    pub fn day(&self, day: u32) -> DayWeather {
        let index = day.saturating_sub(1) as usize;
        let read = |values: &[f32]| values.get(index).map_or(0.0, |&value| f64::from(value));
        DayWeather {
            high_c: read(&self.temperature.max_c),
            low_c: read(&self.temperature.min_c),
            rain_mm: self.rain_mm.get(index).copied().unwrap_or(0.0),
            rain_measured: self.rain_measured,
        }
    }

    /// A day as the morning line and a skipped day name it
    pub fn line(&self, day: u32) -> DayLine {
        DayLine {
            day,
            date: day_label(f64::from(day)),
            weather: self.day(day),
        }
    }
}

/// The three facts of a day's weather, in degrees C and millimeters
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DayWeather {
    pub high_c: f64,
    pub low_c: f64,
    pub rain_mm: f64,
    /// `false` where the year carries no rain and the day's share of the monthly normal stands in
    pub rain_measured: bool,
}

/// One day as a line: its number in the season, its date and its weather
#[derive(Debug, Clone, PartialEq)]
pub struct DayLine {
    pub day: u32,
    /// `day_label`, "Apr 9"
    pub date: String,
    pub weather: DayWeather,
}

#[cfg(test)]
mod tests {
    use crate::garden::Garden;

    #[test]
    fn the_years_hours_land_on_its_days() {
        let garden = Garden::amherst().expect("Amherst and the shipped tables load");
        let weather = &garden.weather;
        let hourly: f64 = garden
            .year
            .weather
            .precip_mm
            .as_ref()
            .expect("Amherst's years carry their rain")
            .iter()
            .map(|&mm| f64::from(mm))
            .sum();
        let daily: f64 = weather.rain_mm.iter().sum();
        assert!((daily - hourly).abs() < 1e-9 * hourly);
        assert!(weather.rain_measured);
        for length in [
            weather.daily.len(),
            weather.temperature.min_c.len(),
            weather.rain_mm.len(),
            weather.open_dli.len(),
            weather.months.len(),
        ] {
            assert_eq!(length, 365);
        }
        // the morning line's facts are the day's own, and its date is the planner's label
        let day = weather.day(200);
        assert_eq!(day.high_c, f64::from(weather.temperature.max_c[199]));
        assert_eq!(day.low_c, f64::from(weather.temperature.min_c[199]));
        assert_eq!(weather.line(32).date, "Feb 1");
        assert_eq!(weather.low_c(366), None);
    }
}
