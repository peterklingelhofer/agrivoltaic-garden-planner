// FAO-56's saturation vapor pressure, read by the Growing Season Index (src/sim/phenology.ts). The
// water balance's copy is `saturation_vapor_pressure_kpa` in crates/agv-agro, and the two are held
// together when the index ports
export const saturationVaporPressureKpa = (tempC: number): number =>
  0.6108 * Math.exp((17.27 * tempC) / (tempC + 237.3))
