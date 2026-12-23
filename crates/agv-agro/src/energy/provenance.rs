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
            "DC power, PVWatts v5: Pdc = (G_cells / 1000) Pdc0 (1 + gamma (T_cell - 25)), G_cells the light that gets through the glass, gamma = -0.0035 per degree C".to_owned(),
            DataTier::B,
            &["dobos2014-pvwatts-v5", "pvlib-python"],
            "pvwatts-v5-dc",
            Some("The coefficient is PVWatts’ own for its premium module, monocrystalline cells of about 19% efficiency under anti-reflective glass"),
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
        // the 3-8% magnitude has no PV-literature source, and the rows' model is Decision Record
        // 2.1. The pointers live here so the sentence on a phone stays short
        cited_computed(
            "Both faces of a row from pvlib’s infinite sheds model: each face takes the sun on its unshaded part, the sky past the row ahead, the light the ground reflects and the light the row ahead’s glass mirrors, the back at the module’s bifaciality".to_owned(),
            DataTier::B,
            &["mikofski2019-bifacial-large-arrays", "pvlib-python"],
            "infinite-sheds-both-faces",
            Some("The rows are taken as rows that never end, except that the outer row’s outward face has no row in front of it, and the ground every face sees is lit and shaded as it is between the rows. A dual-axis array’s panels are counted where they stand, each shaded and hidden by the neighbors in front of it, and past 128 panels a sample of them stands for the rest. Between level rows the row ahead hides the sky’s bright band along the horizon at any spacing, and on a sloped axis it hides part of it. The two-surface inter-reflection term it reuses has an unverifiable 3-8% magnitude: the formula is valid theory, and the range appears in no PV publication"),
        ),
        cited_computed(
            "Loss through the glass, PVWatts v5’s module cover: light that arrives at a slant loses more to reflection than light that arrives square on, for glass of index 1.526 under a coat of 1.3".to_owned(),
            DataTier::B,
            &["dobos2014-pvwatts-v5", "pvlib-python"],
            "pvwatts-v5-module-cover",
            Some("Every module is taken as coated glass on both faces. PVWatts applies the loss to the sun’s direct light, and here the sky’s and the ground’s light take it too, averaged over the angles at which each face sees them. The glass mirrors what it doesn’t let through, once, onto the next row and the ground"),
        ),
        cited_computed(
            "Shade on a module’s cells, Martinez-Moreno et al. 2010: a shaded front keeps (1 - shaded share) (1 - shaded blocks / (blocks + 1)) of its direct light, a block being the cells behind one bypass diode".to_owned(),
            DataTier::B,
            &["martinez-moreno2010-shading-losses", "pvlib-python"],
            "martinez-shaded-blocks",
            Some("Every module is taken as half-cut with three bypass diodes: 3 blocks across and 2 up a module standing in portrait, 2 across and 3 up one lying in landscape. The blocks are counted on one column of modules, where a long string would lose slightly more, and the back face loses its shaded share only"),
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
