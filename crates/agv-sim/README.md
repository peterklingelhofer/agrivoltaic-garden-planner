# agv-sim

The physics core of the agrivoltaic garden planner, in Rust: one implementation of the numbers,
callable from the browser through wasm and from a native binary directly. A second hand-written copy
of the Solar Position Algorithm would be one more place for an error.

## What is here

Solar geometry: NREL's SPA (Reda & Andreas 2008, NREL/TP-560-34302), refraction after Bennett
1982, Kasten & Young 1989 air mass, and the Espenak & Meeus delta-T polynomials.

Plane-of-array irradiance: Perez, Ineichen, Seals, Michalsky & Stewart 1990, with the isotropic
and Hay & Davies 1980 models beside it because the tests use the cheap ones to pin the expensive
one at its degenerate tilts.

Beam/diffuse decomposition: the Erbs, Klein & Duffie 1982 model, Maxwell's DISC 1987, Perez et al.'s
DIRINT 1992 over a 1,260-entry coefficient table, and Engerer 2 with both the 2015 Australian and
the Bright & Engerer 2019 global fits. Every path ends in the component-closure test.

Array geometry and shade: row layout and the four tracker modes, panel snapshots, shadow projection
onto the ground, the infinite-row closed forms for shaded ground fraction, crossed-strings view
factors, interreflection, and the albedo of ground under snow.

The PV chain end to end: both faces of a row in rows that never end (pvlib's infinite sheds, in
`pv/sheds.rs`), a dual-axis array's panels where they stand on their grid (`pv/grid.rs`), what the
modules' glass takes and mirrors (`pv/glass.rs`), cell temperature (Faiman and SAPM), PVWatts DC,
the loss stack, and the inverter with clipping. `agv_annual_chain` takes a whole year across the
wasm boundary in one call because the alternative is 8,760 crossings for arithmetic that costs less
than the crossing.

**This crate is the only implementation.** `bun run test` and `bun run build` both run
`bun run rust:wasm` first, and there's nothing to fall back to. A build with the core switched off
refuses every number.

**The decomposition port narrows to `f32` where the TypeScript did.** The TypeScript it replaced
stored each intermediate irradiance series in a `Float32Array` and carried the narrowed value into
the next line of arithmetic, and `math::through_f32` narrows at those same stores. It matters most
in DIRINT, which selects a table row on a step function: a difference in the last bit of `f64` is a
different coefficient there, and tens of watts. A port that kept everything in `f64` could pick a
different row and give a different result.

## What holds it up

Five kinds of test hold it up, and each makes a different claim. Read what each one can't detect
before trusting any of them.

- `tests/nrel_spa.rs`, `tests/pvlib_transposition.rs`, `tests/pvlib_decomposition.rs` and
  `tests/pvlib_infinite_sheds.rs` check the Rust against **published worked examples**: NREL
  Appendix A.5 to better than 0.001 degrees, pvlib's Perez sky diffuse to within a tenth of a watt
  in all eight clearness bins, pvlib's own DISC and DIRINT output to within a watt, and pvlib's
  infinite sheds, its view factors and both faces of a row, to 1e-9. These say the port is *right*.
- `tests/geometry_spec.rs` checks geometry, shading, view factors and the PV chain against **closed
  forms and PVWatts' published defaults**: the 14.08% loss total, nameplate at standard test
  conditions (STC), crossed strings integrating to 0.5 over the hemisphere. These are the only
  independent check those modules have.
- The tests in `src/pv/grid.rs` check the dual-axis grid against **rays cast at `panel_snapshot`'s
  own quads**: the shade on every panel, the sky, ground and horizon band each face sees past its
  neighbors, and the sun and sky that reach the ground under turned panels. These say the grid
  agrees with the geometry the bake draws. They can't say the bypass-diode model fits a real module.
- `src/sim/rust-geometry-parity.test.ts` holds `panelSnapshot` in `geometry.ts` and
  `beamVisibilityRaster` in `shading.ts` to their Rust counterparts. It says they haven't
  *diverged*, and can't say either is right. `viewfactor.ts`, and `albedoUnderSnow` in
  `src/types/ground.ts`, have Rust counterparts too, and no test compares the two copies in either
  pair.
- `src/sim/core-wiring.test.ts` says the application actually *reaches* the Rust. A perfect port
  routed to nowhere would pass everything above, so each seam is driven with a core that answers
  deliberately wrong.

**A parity test holds two implementations to EACH OTHER, so a convention both copies share is
invisible to it at any tolerance.** A `panel_snapshot` that steps a fixed array's rows
perpendicular to the way its modules face passes parity in both copies and overstates light under
an array by about 23%. So the raster is also checked against the closed form, on an array shaped
the way real ones are, which is the comparison no parity test makes.

## One table is generated, two are maintained by hand

**`src/perez_tables.rs` is generated** by `scripts/generate-rust-tables.mjs` from
`src/sim/perez-tables.ts`, and must not be hand-edited. It's generated because `src/sim/skydome.ts`
reads that table too, and skydome hasn't been ported to Rust. Node 24 imports the TypeScript
directly, so there's no parser and no build step. `bun run generate` rewrites it and CI diffs the
whole crate source directory.

**`src/spa_tables.rs` and `src/dirint_tables.rs` are the only copies** and are maintained by hand
against their published sources. Their headers say so. The DIRINT table is laid out five values to a
line, the size of its innermost dimension, so a diff shows a changed coefficient as a changed
precipitable-water group. One nine-thousand-character line would hide it. Every table carries
`#[rustfmt::skip]` so its shape survives `cargo fmt --check`.

## No dependencies

The crate has no dependencies by design. Its boundary is f64 in and f64 out, which the raw wasm
ABI expresses without wasm-bindgen, and the browser side of it lives in `crates/agv-web/src/lib.rs`
with its counterpart `src/sim/rust-core.ts`. Skipping wasm-bindgen means one less toolchain to
install, no generated JavaScript to commit, and no version to keep in step. The crop science in
`crates/agv-agro` has struct-shaped values, and those cross as JSON through a cdylib of their own,
`crates/agv-agro-web`, built to a second file. Two files, because the page's first paint waits on
the physics and nothing else, and the crop science's JSON boundary is most of the bytes one file
would carry.

## Commands

```bash
bun run rust:test   # cargo test
bun run rust:fmt    # cargo fmt --check, then clippy with warnings denied
bun run rust:wasm   # release builds of agv-web and agv-agro-web for wasm32-unknown-unknown, to public/
bun run rust:size   # both files' bytes, and their brotli sizes where `brotli` is installed
```

`public/agv-sim.wasm` is the physics, 75 kB (31 kB brotli), and `public/agv-agro.wasm` the crop
science, 1.1 MB (266 kB brotli).

`bun run test` builds the wasm first and then runs the suite. It can't skip: there's no second
implementation to fall back to, so a missing core is a failure.

## Running it in the app

**On by default.** `bun run build` runs `bun run rust:wasm` first, and the app fetches
`/agv-sim.wasm` before its first render and `/agv-agro.wasm` right after it. `VITE_RUST_CORE` only
turns the cores OFF, when set to the exact string `off`. That build renders the shell and refuses
every number. Its one use is to check that the refusal is easy to see.

```bash
bun run rust:wasm && bun run build
rustup target add wasm32-unknown-unknown   # ONCE, and the deploy needs it too
```

**A build made without a Rust toolchain fails at the build step**, which is the correct failure:
the alternative is an app that opens and refuses every number.
The Workers Builds command needs `rustup target add wasm32-unknown-unknown` in front of it, and
`scripts/workers-build.sh` is where that lives.
