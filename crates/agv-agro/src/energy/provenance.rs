//! What each stage of the chain rests on, from `src/sim/pv/provenance.ts`.
//!
//! `EnergyPanel` prints every entry. Each primary reference, Faiman 2008, King et al. 2004 and
//! Dobos 2014 included, is in `docs/CITATIONS.csl.json`. pvlib and the Sandia modeling guide stay
//! listed beside them, because the coefficient values were read out of pvlib's implementation,
//! which is a different claim from having no paper at all

use crate::cited::{cited_computed, Cited, DataTier};

/// `PV_CHAIN_PROVENANCE`: one computed record per stage, each written as "what this stage is: how
/// it's computed" or as prose with no equation, with its caveat beside it
pub fn pv_chain_provenance() -> Vec<Cited<String>> {
    vec![
        cited_computed(
            "Cell temperature, Faiman: T_cell = T_air + G_poa / (u0 + u1 * v_wind), u0 = 25.0, u1 = 6.84".to_owned(),
            DataTier::B,
            &["faiman2008-module-temperature", "pvlib-python", "sandia-pvpmc"],
            "faiman-2008",
            Some("Default model: it needs only air temperature and wind speed, and the IEC 61853-2 procedure sets its two coefficients with no per-module-construction figures. It fits a free-standing rack, which is what a raised agrivoltaic structure is. The coefficient values are pvlib’s defaults, read from its implementation. The paper states none of them"),
        ),
        cited_computed(
            "Cell temperature, Sandia/King: T_cell = G_poa exp(a + b v_wind) + T_air + (G_poa / 1000) dT".to_owned(),
            DataTier::B,
            &["king2004-sapm", "pvlib-python", "sandia-pvpmc"],
            "sapm-cell-temperature",
            Some("Faiman is the default, because a, b and dT here are empirical per module construction and mounting, and this app has none of them for a user-entered module"),
        ),
        cited_computed(
            "DC power, PVWatts v5: Pdc = (G_poa / 1000) Pdc0 (1 + gamma (T_cell - 25)), gamma = -0.0047 per degree C".to_owned(),
            DataTier::B,
            &["dobos2014-pvwatts-v5", "pvlib-python"],
            "pvwatts-v5-dc",
            None,
        ),
        cited_computed(
            "Inverter, PVWatts v5 efficiency curve with a hard AC limit, eta_nom = 0.96 against eta_ref = 0.9637".to_owned(),
            DataTier::B,
            &["dobos2014-pvwatts-v5", "king2007-sandia-inverter", "pvlib-python"],
            "pvwatts-v5-inverter",
            Some("Clipping is modeled, because agrivoltaic layouts run high DC:AC ratios. The Sandia/CEC inverter model is cited here as the alternative left unused, because it would need per-inverter coefficients this app lacks"),
        ),
        cited_computed(
            "System losses, PVWatts v5 default stack combining multiplicatively to 14.08%".to_owned(),
            DataTier::B,
            &["dobos2014-pvwatts-v5", "pvlib-python"],
            "pvwatts-v5-losses",
            Some("The shading component is set to zero by default because row-to-row shading is modeled from the layout. The snow component is zero because it’s about snow on the modules, and the albedo term below handles snow on the ground"),
        ),
        // the 3-8% magnitude has no PV-literature source, and the GCR reading is Decision Record
        // 2.1. The pointers live here so the sentence on a phone stays short
        cited_computed(
            "Rear-side irradiance from the pitch-averaged ground reflection seen through the rear view factor (1 + cos tilt) / 2".to_owned(),
            DataTier::B,
            &["marion2017-bifacial", "pvlib-python"],
            "infinite-shed-rear-poa",
            Some("The two-surface inter-reflection term it reuses has an unverifiable 3-8% magnitude: the formula is valid theory, and the range appears in no PV publication. The unshaded ground fraction is taken as 1 - GCR (ground cover ratio), as if the rows ran on forever. A garden array is nearly all edge, so this understates the rear-side gain"),
        ),
        // the values are `GroundCover::albedo` and the seasonal blend is `agv_sim::snow`
        cited_computed(
            "Ground albedo from the plot’s ground cover, blended hour by hour toward settled snow from the site’s monthly temperature and precipitation normals".to_owned(),
            DataTier::C,
            &["oke1987-boundary-layer-climates", "thevenard2006-ground-reflectivity"],
            "ground-cover-albedo-with-seasonal-snow",
            Some("Both halves are this app’s own. The per-cover values are points chosen inside published ranges for the nearest tabulated surface, because no source measures a garden’s own mulch. The snow weighting is a seasonal shape from monthly normals, with no account of a particular winter, of melt and refreeze, or of drifting. The renderer draws the winter ground with the same function, so the picture matches the figure"),
        ),
        cited_computed(
            "Land equivalent ratio, electricity term: agrivoltaic AC energy per unit land over a sole-use reference array on the same land".to_owned(),
            DataTier::B,
            &["dupraz2011-agrivoltaics"],
            "ler-electricity-term",
            Some("Dupraz et al. 2011 give the LER formulation. The reference system definition is this app’s own, and it’s stated with the report, because the ratio is meaningless without it"),
        ),
    ]
}
