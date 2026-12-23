// the glass of a module as the light bake mirrors it, on both faces: one coat of index 1.3 over
// glass of index 1.526, the cover `crates/agv-sim/src/pv/glass.rs` gives the electricity chain
export const N_COAT = 1.3
export const N_GLASS = 1.526

// Fresnel's reflectance of s and of p polarized light at a boundary from index `na` into `nb`, met
// at the cosine `ca`, and the cosine of the angle past it
const boundary = (na: number, ca: number, nb: number): readonly [number, number, number] => {
  const sine = Math.min((na / nb) * Math.sqrt(Math.max(0, 1 - ca * ca)), 1)
  const cb = Math.sqrt(1 - sine * sine)
  return [
    ((na * ca - nb * cb) / (na * ca + nb * cb)) ** 2,
    ((na * cb - nb * ca) / (na * cb + nb * ca)) ** 2,
    cb,
  ]
}

// the share of one polarization that gets through two boundaries, the light bouncing between them
// counted
const through = (upper: number, lower: number): number =>
  ((1 - upper) * (1 - lower)) / (1 - upper * lower)

/**
 * The share of the light meeting a face at `cosAoi` that it sends back: 1 minus what gets through
 * the coat into the glass, the mean of the two polarizations
 */
export const glassReflectance = (cosAoi: number): number => {
  const [s1, p1, coat] = boundary(1, Math.max(0, Math.min(1, cosAoi)), N_COAT)
  const [s2, p2] = boundary(N_COAT, coat, N_GLASS)
  return 1 - 0.5 * (through(s1, s2) + through(p1, p2))
}
