// GENERATED FILE. Do not edit by hand
// Source of truth: docs/crop-yields.json
// Written by scripts/generate-yields.mjs, which `bun run generate` runs
import type { CitationId } from '../../types/citation-ids.generated'

/**
 * A crop's yield in full sun, in kg/m² a season: the lowest to the highest of the figures the
 * record holds for it, each converted to kg/m² by its unit and the row spacing or plant density
 * given with it, with the lowest tier among their sources (B below A), their citekeys and a
 * sentence per figure
 */
export interface FullSunYieldRow {
  readonly lowerKgPerM2: number
  readonly upperKgPerM2: number
  readonly tier: 'A' | 'B'
  /** What the figures weigh where that isn't the crop as picked */
  readonly basis?: 'dried leaf' | 'seed'
  readonly citations: readonly [CitationId, ...CitationId[]]
  readonly derivation: string
}

/**
 * Every catalog crop the record covers, keyed by crop id, which `expandRow` reads. Of these, 62
 * crops have two or more figures, and the median half-width over the midpoint among them is 41%.
 * The 74 crops with one figure are that figure plus or minus as much, which is this app’s own
 * allowance: a design figure no source sets
 */
export const FULL_SUN_YIELD: Readonly<Record<string, FullSunYieldRow>> = {
  tomato: {
    lowerKgPerM2: 1.221,
    upperKgPerM2: 9.765,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'fontenot2007-lsu-garden-yields',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Tomatoes 18-36 in 36-50 in 7 transplants 15-45 lbs’ per 10 ft of row at 36 in between rows, 2.4 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Tomatoes 18-36 in 36-50 in 7 transplants 15-45 lbs’ per 10 ft of row at 50 in between rows, 5.3 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Tomatoes 10 lb.’ per 10 ft of row at 36 in between rows, 1.6 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 4. Upham et al. 2023 prints ‘Tomatoes 10 lb.’ per 10 ft of row at 48 in between rows, 1.2 kg/m². Jauron 2013 prints ‘Tomatoes 2–5 plants 4 24–36 36–48 70–90 60 lb.’ per 10 ft of row at 36 in between rows, 9.8 kg/m². Jauron 2013 prints ‘Tomatoes 2–5 plants 4 24–36 36–48 70–90 60 lb.’ per 10 ft of row at 48 in between rows, 7.3 kg/m². Fontenot et al. 2007 prints ‘Tomatoes: 250 lbs.’ per 100 ft of row at 36 in between rows, 4.1 kg/m². The page puts rows at least 36 to 42 inches apart. Fontenot et al. 2007 prints ‘Tomatoes: 250 lbs.’ per 100 ft of row at 42 in between rows, 3.5 kg/m². Fontenot et al. 2007 prints ‘Tomatoes (cherry): 450 lbs.’ per 100 ft of row at 36 in between rows, 7.3 kg/m². The page puts rows at least 36 to 42 inches apart. Cherry tomatoes. Fontenot et al. 2007 prints ‘Tomatoes (cherry): 450 lbs.’ per 100 ft of row at 42 in between rows, 6.3 kg/m². Baldwin 2011 prints ‘Tomatoes 0.25 20,000 115 230 60 2 24 30 17,424 8,712 100’ per 100 ft of row at 60 in between rows, 2.2 kg/m². The figure is the table's yield per 100 ft bed, 230 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 11 figures to the highest, 1.2 to 9.8 kg/m²",
  },
  'pepper-sweet': {
    lowerKgPerM2: 0.9765,
    upperKgPerM2: 3.255,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'fontenot2007-lsu-garden-yields',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Peppers 12-24 in 30-36 in 10 transplants 5-18 lbs’ per 10 ft of row at 30 in between rows, 0.98 kg/m². The row is Peppers, sweet or hot unsaid. Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Peppers 12-24 in 30-36 in 10 transplants 5-18 lbs’ per 10 ft of row at 36 in between rows, 2.9 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Peppers 6 lb.’ per 10 ft of row at 36 in between rows, 0.98 kg/m². The row is Peppers, sweet or hot unsaid. The between-row spacing is from the guide's Vegetable Crop Information table, p. 4. Fontenot et al. 2007 prints ‘Pepper (bell): 125 lbs.’ per 100 ft of row at 36 in between rows, 2 kg/m². The page puts rows at least 36 to 42 inches apart. Fontenot et al. 2007 prints ‘Pepper (bell): 125 lbs.’ per 100 ft of row at 42 in between rows, 1.7 kg/m². Fontenot et al. 2007 prints ‘Pepper (cubanelle): 200 lbs.’ per 100 ft of row at 36 in between rows, 3.3 kg/m². The page puts rows at least 36 to 42 inches apart. Cubanelle, a sweet pepper. Fontenot et al. 2007 prints ‘Pepper (cubanelle): 200 lbs.’ per 100 ft of row at 42 in between rows, 2.8 kg/m². Baldwin 2011 prints ‘Peppers 0.02 20,000 115 230 60 2 18 18 17,424 11,616 133’ per 100 ft of row at 60 in between rows, 2.2 kg/m². The row is Peppers, sweet or hot unsaid. The figure is the table's yield per 100 ft bed, 230 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 8 figures to the highest, 0.98 to 3.3 kg/m²",
  },
  'pepper-hot': {
    lowerKgPerM2: 0.9765,
    upperKgPerM2: 2.929,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Peppers 12-24 in 30-36 in 10 transplants 5-18 lbs’ per 10 ft of row at 30 in between rows, 0.98 kg/m². The row is Peppers, sweet or hot unsaid. Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Peppers 12-24 in 30-36 in 10 transplants 5-18 lbs’ per 10 ft of row at 36 in between rows, 2.9 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Peppers 6 lb.’ per 10 ft of row at 36 in between rows, 0.98 kg/m². The row is Peppers, sweet or hot unsaid. The between-row spacing is from the guide's Vegetable Crop Information table, p. 4. Baldwin 2011 prints ‘Peppers 0.02 20,000 115 230 60 2 18 18 17,424 11,616 133’ per 100 ft of row at 60 in between rows, 2.2 kg/m². The row is Peppers, sweet or hot unsaid. The figure is the table's yield per 100 ft bed, 230 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 4 figures to the highest, 0.98 to 2.9 kg/m²",
  },
  eggplant: {
    lowerKgPerM2: 1.627,
    upperKgPerM2: 2.441,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'fontenot2007-lsu-garden-yields',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Eggplant 18-24 in 30-42 in 7 transplants 10-12 lbs’ per 10 ft of row at 30 in between rows, 2 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Eggplant 18-24 in 30-42 in 7 transplants 10-12 lbs’ per 10 ft of row at 42 in between rows, 1.7 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Eggplant 10 lb.’ per 10 ft of row at 36 in between rows, 1.6 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. Fontenot et al. 2007 prints ‘Eggplants: 150 lbs.’ per 100 ft of row at 36 in between rows, 2.4 kg/m². The page puts rows at least 36 to 42 inches apart. Fontenot et al. 2007 prints ‘Eggplants: 150 lbs.’ per 100 ft of row at 42 in between rows, 2.1 kg/m². Baldwin 2011 prints ‘Eggplant 0.02 20,000 115 230 60 2 24 60 17,424 8,712 100’ per 100 ft of row at 60 in between rows, 2.2 kg/m². The figure is the table's yield per 100 ft bed, 230 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 6 figures to the highest, 1.6 to 2.4 kg/m²",
  },
  tomatillo: {
    lowerKgPerM2: 0.7951,
    upperKgPerM2: 1.9,
    tier: 'B',
    citations: ['baldwin2011-cefs-vegetable-planting-guide'],
    derivation:
      "Baldwin 2011 prints ‘Tomatillos 0.10 12,000 69 138 60 2 24 18 17,424 8,712 100’ per 100 ft of row at 60 in between rows, 1.3 kg/m². The figure is the table's yield per 100 ft bed, 138 lbs, at its bed spacing of 60 in. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.8 to 1.9 kg/m²",
  },
  'ground-cherry': {
    lowerKgPerM2: 2.96,
    upperKgPerM2: 4.547,
    tier: 'B',
    citations: ['garfield2015-sare-fne15-828-ground-cherry'],
    derivation:
      "Garfield 2015 prints ‘Totals are per 100 foot row (50 plants per row). [...] Calliope control planting: Total hours-20.2, Yield- 158.15 lbs’ per 100 ft of row, read at the catalog’s 31 in between rows, 3 kg/m². The unpruned control row of 'Cossack Pineapple' at Calliope Farm, Maryland, set 2 ft apart in a bed 3 ft wide. The report prints no between-row spacing, so the catalog's stands in. Garfield 2015 prints ‘Totals are per 100 foot row (50 plants per row). [...] LESREC control planting: Total hours-37.06, Yield- 242.9 lbs’ per 100 ft of row, read at the catalog’s 31 in between rows, 4.5 kg/m². The unpruned control row at the Lower Eastern Shore Research and Education Center, Maryland. The band runs from the lowest of the 2 figures to the highest, 3 to 4.5 kg/m²",
  },
  cucumber: {
    lowerKgPerM2: 0.8137,
    upperKgPerM2: 2.767,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'fontenot2007-lsu-garden-yields',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Cucumbers 12-18 in 48-72 in 10 transplants 8-10 lbs’ per 10 ft of row at 48 in between rows, 0.98 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Cucumbers 12-18 in 48-72 in 10 transplants 8-10 lbs’ per 10 ft of row at 72 in between rows, 0.81 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Cucumbers 12 lb.’ per 10 ft of row at 48 in between rows, 1.5 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. Upham et al. 2023 prints ‘Cucumbers 12 lb.’ per 10 ft of row at 72 in between rows, 0.98 kg/m². Jauron 2013 prints ‘Cucumbers ½ packet 4, 5 15–18 48–60 50–70 10 lb.’ per 10 ft of row at 48 in between rows, 1.2 kg/m². Jauron 2013 prints ‘Cucumbers ½ packet 4, 5 15–18 48–60 50–70 10 lb.’ per 10 ft of row at 60 in between rows, 0.98 kg/m². Fontenot et al. 2007 prints ‘Cucumber: 170 lbs.’ per 100 ft of row at 36 in between rows, 2.8 kg/m². The page puts rows at least 36 to 42 inches apart. Fontenot et al. 2007 prints ‘Cucumber: 170 lbs.’ per 100 ft of row at 42 in between rows, 2.4 kg/m². Baldwin 2011 prints ‘Cucumbers 1.00 20,000 230 230 60 1 12 60 8,712 8,712 100’ per 100 ft of row at 60 in between rows, 2.2 kg/m². The figure is the table's yield per 100 ft bed, 230 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 9 figures to the highest, 0.81 to 2.8 kg/m²",
  },
  'bitter-melon': {
    lowerKgPerM2: 0.9372,
    upperKgPerM2: 2.084,
    tier: 'B',
    citations: ['perez2019-bitter-melon-texas'],
    derivation:
      "Perez et al. 2019 prints ‘The yield of the first year of evaluation was comparable to other bitter melon growing regions, ranging from 9371.5 kg ha-1 for the Japanese Spindle cultivar to 20 839.1 kg ha-1 for the Hong Kong Green cultivar.’ in kilograms per hectare, 0.94 kg/m². The lowest-yielding of five cultivars in the trial's first year at College Station, Texas. Perez et al. 2019 prints ‘The yield of the first year of evaluation was comparable to other bitter melon growing regions, ranging from 9371.5 kg ha-1 for the Japanese Spindle cultivar to 20 839.1 kg ha-1 for the Hong Kong Green cultivar.’ in kilograms per hectare, 2.1 kg/m². The highest-yielding of the five cultivars that year. The band runs from the lowest of the 2 figures to the highest, 0.94 to 2.1 kg/m²",
  },
  'squash-summer': {
    lowerKgPerM2: 1.116,
    upperKgPerM2: 7.812,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'fontenot2007-lsu-garden-yields',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Squash, summer 18-36 in 36-60 in 1/10 oz seed 20-80 lbs’ per 10 ft of row at 36 in between rows, 3.3 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Squash, summer 18-36 in 36-60 in 1/10 oz seed 20-80 lbs’ per 10 ft of row at 60 in between rows, 7.8 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Squash, summer 15 lb.’ per 10 ft of row at 48 in between rows, 1.8 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 4. Upham et al. 2023 prints ‘Squash, summer 15 lb.’ per 10 ft of row at 72 in between rows, 1.2 kg/m². Fontenot et al. 2007 prints ‘Squash (summer): 80 lbs.’ per 100 ft of row at 36 in between rows, 1.3 kg/m². The page puts rows at least 36 to 42 inches apart. Fontenot et al. 2007 prints ‘Squash (summer): 80 lbs.’ per 100 ft of row at 42 in between rows, 1.1 kg/m². Baldwin 2011 prints ‘Summer squash 2.00 20,000 115 230 60 2 24 18 17,424 8,712 100’ per 100 ft of row at 60 in between rows, 2.2 kg/m². The figure is the table's yield per 100 ft bed, 230 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 7 figures to the highest, 1.1 to 7.8 kg/m²",
  },
  'squash-winter': {
    lowerKgPerM2: 0.6103,
    upperKgPerM2: 3.906,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'fontenot2007-lsu-garden-yields',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Squash, winter 2-4 ft 3-10 ft 1/10 oz seed 10-80 lbs’ per 10 ft of row at 36 in between rows, 1.6 kg/m². The table prints the distance between rows in feet, 3-10 ft, read here in inches. Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Squash, winter 2-4 ft 3-10 ft 1/10 oz seed 10-80 lbs’ per 10 ft of row at 120 in between rows, 3.9 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Squash, winter 10 lb.’ per 10 ft of row at 96 in between rows, 0.61 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 4. Jauron 2013 prints ‘Pumpkins (winter squash) 1–2 hills 4 24–36 72–84 90–120 40 lb.’ per 10 ft of row at 72 in between rows, 3.3 kg/m². One row, Pumpkins (winter squash), covers both crops. Jauron 2013 prints ‘Pumpkins (winter squash) 1–2 hills 4 24–36 72–84 90–120 40 lb.’ per 10 ft of row at 84 in between rows, 2.8 kg/m². Fontenot et al. 2007 prints ‘Squash (winter): 150 lbs.’ per 100 ft of row at 36 in between rows, 2.4 kg/m². The page puts rows at least 36 to 42 inches apart. Fontenot et al. 2007 prints ‘Squash (winter): 150 lbs.’ per 100 ft of row at 42 in between rows, 2.1 kg/m². Baldwin 2011 prints ‘Winter squash 1.50 10,000 115 115 60 1 24 60 8,712 4,356 50’ per 100 ft of row at 60 in between rows, 1.1 kg/m². The figure is the table's yield per 100 ft bed, 115 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 8 figures to the highest, 0.61 to 3.9 kg/m²",
  },
  pumpkin: {
    lowerKgPerM2: 0.651,
    upperKgPerM2: 3.255,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'fontenot2007-lsu-garden-yields',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Pumpkin 2-4’ 5-8’ 1/20 oz seed 10-20 lbs’ per 10 ft of row at 60 in between rows, 0.98 kg/m². The table prints the distance between rows in feet, 5-8 ft, read here in inches. Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Pumpkin 2-4’ 5-8’ 1/20 oz seed 10-20 lbs’ per 10 ft of row at 96 in between rows, 1.2 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Pumpkins 10 lb.’ per 10 ft of row at 72 in between rows, 0.81 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 4. Upham et al. 2023 prints ‘Pumpkins 10 lb.’ per 10 ft of row at 90 in between rows, 0.65 kg/m². Jauron 2013 prints ‘Pumpkins (winter squash) 1–2 hills 4 24–36 72–84 90–120 40 lb.’ per 10 ft of row at 72 in between rows, 3.3 kg/m². One row, Pumpkins (winter squash), covers both crops. Jauron 2013 prints ‘Pumpkins (winter squash) 1–2 hills 4 24–36 72–84 90–120 40 lb.’ per 10 ft of row at 84 in between rows, 2.8 kg/m². Fontenot et al. 2007 prints ‘Pumpkin: 150 lbs.’ per 100 ft of row at 36 in between rows, 2.4 kg/m². The page puts rows at least 36 to 42 inches apart. Fontenot et al. 2007 prints ‘Pumpkin: 150 lbs.’ per 100 ft of row at 42 in between rows, 2.1 kg/m². The band runs from the lowest of the 8 figures to the highest, 0.65 to 3.3 kg/m²",
  },
  melon: {
    lowerKgPerM2: 1.465,
    upperKgPerM2: 1.68,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Muskmelon 24-36 in 60-90 in 5 transplants 15-25 lbs’ per 10 ft of row at 60 in between rows, 1.5 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Muskmelon 24-36 in 60-90 in 5 transplants 15-25 lbs’ per 10 ft of row at 90 in between rows, 1.6 kg/m². Read as the high yield at the wide row spacing. Baldwin 2011 prints ‘Cantaloupes 0.25 15,000 172 172 60 1 36 60 8,712 2,904 33’ per 100 ft of row at 60 in between rows, 1.7 kg/m². The figure is the table's yield per 100 ft bed, 172 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 3 figures to the highest, 1.5 to 1.7 kg/m²",
  },
  watermelon: {
    lowerKgPerM2: 0.7812,
    upperKgPerM2: 2.246,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Watermelon 3-4 ft 5-10 ft 3 transplants 8-40 lbs’ per 10 ft of row at 60 in between rows, 0.78 kg/m². The table prints the distance between rows in feet, 5-10 ft, read here in inches. Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Watermelon 3-4 ft 5-10 ft 3 transplants 8-40 lbs’ per 10 ft of row at 120 in between rows, 2 kg/m². Read as the high yield at the wide row spacing. Baldwin 2011 prints ‘Watermelons 0.66 20,000 230 230 60 1 36 60 8,712 2,904 33’ per 100 ft of row at 60 in between rows, 2.2 kg/m². The figure is the table's yield per 100 ft bed, 230 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 3 figures to the highest, 0.78 to 2.2 kg/m²",
  },
  okra: {
    lowerKgPerM2: 0.8137,
    upperKgPerM2: 2.848,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'fontenot2007-lsu-garden-yields',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Okra 12-18 in 36-48 in 15 transplants 5-10 lbs’ per 10 ft of row at 36 in between rows, 0.81 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Okra 12-18 in 36-48 in 15 transplants 5-10 lbs’ per 10 ft of row at 48 in between rows, 1.2 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Okra 10 lb.’ per 10 ft of row at 36 in between rows, 1.6 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. Jauron 2013 prints ‘Okra ¼ oz. 4 18–24 30–36 60–70 5 lb.’ per 10 ft of row at 30 in between rows, 0.98 kg/m². Jauron 2013 prints ‘Okra ¼ oz. 4 18–24 30–36 60–70 5 lb.’ per 10 ft of row at 36 in between rows, 0.81 kg/m². Fontenot et al. 2007 prints ‘Okra: 175 lbs.’ per 100 ft of row at 36 in between rows, 2.8 kg/m². The page puts rows at least 36 to 42 inches apart. Fontenot et al. 2007 prints ‘Okra: 175 lbs.’ per 100 ft of row at 42 in between rows, 2.4 kg/m². Baldwin 2011 prints ‘Okra 1.00 8,000 31 92 60 3 12 60 26,136 26,136 300’ per 100 ft of row at 60 in between rows, 0.9 kg/m². The figure is the table's yield per 100 ft bed, 92 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 8 figures to the highest, 0.81 to 2.8 kg/m²",
  },
  'bean-bush': {
    lowerKgPerM2: 0.6738,
    upperKgPerM2: 1.953,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Beans, bush 1-3 in 24-36 in 1 oz seed 3-5 lbs’ per 10 ft of row at 24 in between rows, 0.73 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Beans, bush 1-3 in 24-36 in 1 oz seed 3-5 lbs’ per 10 ft of row at 36 in between rows, 0.81 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Beans, snap bush 12 lb.’ per 10 ft of row at 36 in between rows, 2 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. Jauron 2013 prints ‘Beans, bush 1½ oz. 4, 5 2–3 24 50–60 6 lb.’ per 10 ft of row at 24 in between rows, 1.5 kg/m². Baldwin 2011 prints ‘Snap beans 16.00 6,000 23 69 60 3 3 30 26,136 104,544 1,200’ per 100 ft of row at 60 in between rows, 0.67 kg/m². The row is Snap beans, bush or pole unsaid. The figure is the table's yield per 100 ft bed, 69 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 5 figures to the highest, 0.67 to 2 kg/m²",
  },
  'bean-pole': {
    lowerKgPerM2: 0.6738,
    upperKgPerM2: 1.831,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Beans, pole 4-12 in 36-48 in 1 oz seed 6-10 lbs’ per 10 ft of row at 36 in between rows, 0.98 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Beans, pole 4-12 in 36-48 in 1 oz seed 6-10 lbs’ per 10 ft of row at 48 in between rows, 1.2 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Beans, snap pole 15 lb.’ per 10 ft of row at 48 in between rows, 1.8 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. Upham et al. 2023 prints ‘Beans, snap pole 15 lb.’ per 10 ft of row at 60 in between rows, 1.5 kg/m². Jauron 2013 prints ‘Beans, pole 1 oz. 4 4–6 24 60-70 3–4 lb.’ per 10 ft of row at 24 in between rows, 0.73 kg/m². The low end of the printed yield. Jauron 2013 prints ‘Beans, pole 1 oz. 4 4–6 24 60-70 3–4 lb.’ per 10 ft of row at 24 in between rows, 0.98 kg/m². The high end of the printed yield. Baldwin 2011 prints ‘Snap beans 16.00 6,000 23 69 60 3 3 30 26,136 104,544 1,200’ per 100 ft of row at 60 in between rows, 0.67 kg/m². The row is Snap beans, bush or pole unsaid. The figure is the table's yield per 100 ft bed, 69 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 7 figures to the highest, 0.67 to 1.8 kg/m²",
  },
  'lima-bean': {
    lowerKgPerM2: 0.4069,
    upperKgPerM2: 0.9765,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'fontenot2007-lsu-garden-yields',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Beans, lima 3-6 in 24-36 in 1 oz seed 4-6 lbs’ per 10 ft of row at 24 in between rows, 0.98 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Beans, lima 3-6 in 24-36 in 1 oz seed 4-6 lbs’ per 10 ft of row at 36 in between rows, 0.98 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Beans, lima bush 2.5 lb. shelled’ per 10 ft of row at 36 in between rows, 0.41 kg/m². The guide gives one spacing row for bush beans and one for pole beans. The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. Upham et al. 2023 prints ‘Beans, lima pole 5 lb. shelled’ per 10 ft of row at 48 in between rows, 0.61 kg/m². The guide gives one spacing row for bush beans and one for pole beans. The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. Upham et al. 2023 prints ‘Beans, lima pole 5 lb. shelled’ per 10 ft of row at 60 in between rows, 0.49 kg/m². Jauron 2013 prints ‘Beans, lima 1½ oz. 4 4–6 24 65–90 2 lb.’ per 10 ft of row at 24 in between rows, 0.49 kg/m². Fontenot et al. 2007 prints ‘Lima Bean – Bush: 1 bushel shelled (32 lbs.)’ per 100 ft of row at 36 in between rows, 0.52 kg/m². The page puts rows at least 36 to 42 inches apart. Shelled beans: the page prints 1 bushel and its weight, 32 lbs. Fontenot et al. 2007 prints ‘Lima Bean – Bush: 1 bushel shelled (32 lbs.)’ per 100 ft of row at 42 in between rows, 0.45 kg/m². The band runs from the lowest of the 8 figures to the highest, 0.41 to 0.98 kg/m²",
  },
  'bean-runner': {
    lowerKgPerM2: 0.59,
    upperKgPerM2: 1.41,
    tier: 'B',
    citations: ['prosea-phaseolus-coccineus'],
    derivation:
      'Smartt n.d. prints ‘Green pod yields of 10 t/ha and seed yields of 1.5 t/ha are possible.’ in metric tons per hectare, 1 kg/m². Green pods, the way the catalog picks the crop. The same sentence gives 1.5 t/ha for dry seed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.59 to 1.4 kg/m²',
  },
  'pea-garden': {
    lowerKgPerM2: 0.4882,
    upperKgPerM2: 1.172,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'fontenot2007-lsu-garden-yields',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Peas, garden 2-3 in 12-30 in 1/2 oz seed 2-6 lbs’ per 10 ft of row at 12 in between rows, 0.98 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Peas, garden 2-3 in 12-30 in 1/2 oz seed 2-6 lbs’ per 10 ft of row at 30 in between rows, 1.2 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Peas, English 2 lb.’ per 10 ft of row at 12 in between rows, 0.98 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 4. Upham et al. 2023 prints ‘Peas, English 2 lb.’ per 10 ft of row at 24 in between rows, 0.49 kg/m². Jauron 2013 prints ‘Peas 1½ oz. 1, 2 2–3 18–24 50–75 3 lb.’ per 10 ft of row at 18 in between rows, 0.98 kg/m². Jauron 2013 prints ‘Peas 1½ oz. 1, 2 2–3 18–24 50–75 3 lb.’ per 10 ft of row at 24 in between rows, 0.73 kg/m². Fontenot et al. 2007 prints ‘Peas (English): 40 lbs.’ per 100 ft of row at 36 in between rows, 0.65 kg/m². The page puts rows at least 36 to 42 inches apart. Fontenot et al. 2007 prints ‘Peas (English): 40 lbs.’ per 100 ft of row at 42 in between rows, 0.56 kg/m². Fontenot et al. 2007 prints ‘Pea (snow): 65 lbs.’ per 100 ft of row at 36 in between rows, 1.1 kg/m². The page puts rows at least 36 to 42 inches apart. Snow peas, picked as pods. Fontenot et al. 2007 prints ‘Pea (snow): 65 lbs.’ per 100 ft of row at 42 in between rows, 0.91 kg/m². Baldwin 2011 prints ‘Snap Peas 24.00 6,000 34 69 60 2 2 30 17,424 104,544 1,200’ per 100 ft of row at 60 in between rows, 0.67 kg/m². The figure is the table's yield per 100 ft bed, 69 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 11 figures to the highest, 0.49 to 1.2 kg/m²",
  },
  'fava-bean': {
    lowerKgPerM2: 0.1556,
    upperKgPerM2: 0.3718,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","420","\'01243","Broad beans and horse beans, green","5412","Yield","2024","2024","kg/ha","2636.600000","E",’ in kilograms per hectare, 0.26 kg/m². Green beans, picked fresh. FAOSTAT flags the 2024 figure E, \'Estimated value\'. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.16 to 0.37 kg/m²',
  },
  cowpea: {
    lowerKgPerM2: 0.279,
    upperKgPerM2: 2.929,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'fontenot2007-lsu-garden-yields',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Peas, southern (cowpeas) 3-4 in 24-36 in 1 oz seed 5-18 lbs’ per 10 ft of row at 24 in between rows, 1.2 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Peas, southern (cowpeas) 3-4 in 24-36 in 1 oz seed 5-18 lbs’ per 10 ft of row at 36 in between rows, 2.9 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Peas, southern 4 lb.’ per 10 ft of row, read at the catalog’s 12 in between rows, 2 kg/m². Fontenot et al. 2007 prints ‘Peas (southern): 20 lbs. shelled’ per 100 ft of row at 36 in between rows, 0.33 kg/m². The page puts rows at least 36 to 42 inches apart. Shelled peas. Fontenot et al. 2007 prints ‘Peas (southern): 20 lbs. shelled’ per 100 ft of row at 42 in between rows, 0.28 kg/m². Baldwin 2011 prints ‘Southern peas 24.00 5,000 19 57 60 3 4 30 26,136 78,408 900’ per 100 ft of row at 60 in between rows, 0.56 kg/m². The figure is the table's yield per 100 ft bed, 57 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 6 figures to the highest, 0.28 to 2.9 kg/m²",
  },
  'soybean-edamame': {
    lowerKgPerM2: 0.3284,
    upperKgPerM2: 0.7848,
    tier: 'B',
    citations: ['baldwin2011-cefs-vegetable-planting-guide'],
    derivation:
      "Baldwin 2011 prints ‘Edamame 16.00 5,000 19 57 60 3 3 12 26,136 104,544 1,200’ per 100 ft of row at 60 in between rows, 0.56 kg/m². The figure is the table's yield per 100 ft bed, 57 lbs, at its bed spacing of 60 in. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.33 to 0.78 kg/m²",
  },
  soybean: {
    lowerKgPerM2: 0.2013,
    upperKgPerM2: 0.4812,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","236","\'0141","Soya beans","5412","Yield","2024","2024","kg/ha","3412.500000","A",’ in kilograms per hectare, 0.34 kg/m². With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.2 to 0.48 kg/m²',
  },
  lentil: {
    lowerKgPerM2: 0.06627,
    upperKgPerM2: 0.1584,
    tier: 'A',
    basis: 'seed',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","201","\'01704","Lentils, dry","5412","Yield","2024","2024","kg/ha","1123.200000","A",’ in kilograms per hectare, 0.11 kg/m². With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.066 to 0.16 kg/m²',
  },
  chickpea: {
    lowerKgPerM2: 0.07564,
    upperKgPerM2: 0.1808,
    tier: 'A',
    basis: 'seed',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","191","\'01703","Chick peas, dry","5412","Yield","2024","2024","kg/ha","1282.000000","A",’ in kilograms per hectare, 0.13 kg/m². With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.076 to 0.18 kg/m²',
  },
  peanut: {
    lowerKgPerM2: 0.2425,
    upperKgPerM2: 0.5797,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","242","\'0142","Groundnuts, excluding shelled","5412","Yield","2024","2024","kg/ha","4111.000000","A",’ in kilograms per hectare, 0.41 kg/m². Groundnuts in the shell. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.24 to 0.58 kg/m²',
  },
  'sweet-corn': {
    lowerKgPerM2: 1.23,
    upperKgPerM2: 1.709,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Corn, sweet 6-12 in 24-36 in 1/2 oz seed 7-10 lbs’ per 10 ft of row at 24 in between rows, 1.7 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Corn, sweet 6-12 in 24-36 in 1/2 oz seed 7-10 lbs’ per 10 ft of row at 36 in between rows, 1.6 kg/m². Read as the high yield at the wide row spacing. Baldwin 2011 prints ‘Sweet corn 3.00 11,000 63 126 60 2 12 30 17,424 17,424 200’ per 100 ft of row at 60 in between rows, 1.2 kg/m². The figure is the table's yield per 100 ft bed, 126 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 3 figures to the highest, 1.2 to 1.7 kg/m²",
  },
  'corn-grain': {
    lowerKgPerM2: 0.6642,
    upperKgPerM2: 1.587,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","56","\'0112","Maize (corn)","5412","Yield","2024","2024","kg/ha","11256.800000","A",’ in kilograms per hectare, 1.1 kg/m². With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.66 to 1.6 kg/m²',
  },
  'wheat-spring': {
    lowerKgPerM2: 0.2033,
    upperKgPerM2: 0.4859,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","15","\'0111","Wheat","5412","Yield","2024","2024","kg/ha","3446.200000","A",’ in kilograms per hectare, 0.34 kg/m². FAOSTAT has one wheat item, winter and spring wheat together. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.2 to 0.49 kg/m²',
  },
  barley: {
    lowerKgPerM2: 0.2435,
    upperKgPerM2: 0.5819,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","44","\'0115","Barley","5412","Yield","2024","2024","kg/ha","4127.200000","A",’ in kilograms per hectare, 0.41 kg/m². With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.24 to 0.58 kg/m²',
  },
  oat: {
    lowerKgPerM2: 0.1619,
    upperKgPerM2: 0.3869,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","75","\'0117","Oats","5412","Yield","2024","2024","kg/ha","2744.300000","A",’ in kilograms per hectare, 0.27 kg/m². With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.16 to 0.39 kg/m²',
  },
  'rye-cereal': {
    lowerKgPerM2: 0.1357,
    upperKgPerM2: 0.3242,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","71","\'0116","Rye","5412","Yield","2024","2024","kg/ha","2299.600000","A",’ in kilograms per hectare, 0.23 kg/m². With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.14 to 0.32 kg/m²',
  },
  quinoa: {
    lowerKgPerM2: 0.1681,
    upperKgPerM2: 0.2018,
    tier: 'B',
    basis: 'seed',
    citations: ['wieme2021-wsu-fs355e-quinoa'],
    derivation:
      'Wieme et al. 2021 prints ‘The quinoa production in Colorado, southeastern Idaho, and California averaged yields of 1,500–1,800 lb/acre in 2018.’ in pounds per acre, 0.17 kg/m². Seed. The low end of the 2018 production averages, which the same section calls a reasonable yield for Washington growers. Wieme et al. 2021 prints ‘The quinoa production in Colorado, southeastern Idaho, and California averaged yields of 1,500–1,800 lb/acre in 2018.’ in pounds per acre, 0.2 kg/m². The high end of the same range. The band runs from the lowest of the 2 figures to the highest, 0.17 to 0.2 kg/m²',
  },
  flax: {
    lowerKgPerM2: 0.06401,
    upperKgPerM2: 0.153,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","333","\'01441","Linseed","5412","Yield","2024","2024","kg/ha","1084.900000","A",’ in kilograms per hectare, 0.11 kg/m². With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.064 to 0.15 kg/m²',
  },
  canola: {
    lowerKgPerM2: 0.1181,
    upperKgPerM2: 0.2821,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","270","\'01443","Rape or colza seed","5412","Yield","2024","2024","kg/ha","2000.900000","A",’ in kilograms per hectare, 0.2 kg/m². With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.12 to 0.28 kg/m²',
  },
  safflower: {
    lowerKgPerM2: 0.07934,
    upperKgPerM2: 0.1896,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","280","\'01446","Safflower seed","5412","Yield","2024","2024","kg/ha","1344.800000","A",’ in kilograms per hectare, 0.13 kg/m². With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.079 to 0.19 kg/m²',
  },
  potato: {
    lowerKgPerM2: 1.627,
    upperKgPerM2: 7.324,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'fontenot2007-lsu-garden-yields',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Potatoes 10-18 in 24-42 in 1 lb 10-20 lbs’ per 10 ft of row at 24 in between rows, 2.4 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Potatoes 10-18 in 24-42 in 1 lb 10-20 lbs’ per 10 ft of row at 42 in between rows, 2.8 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Potatoes, Irish 10 lb.’ per 10 ft of row at 36 in between rows, 1.6 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 4. Jauron 2013 prints ‘Potatoes (Irish) 10 pieces 1, 2, 3 12 24–36 100–140 30 lb.’ per 10 ft of row at 24 in between rows, 7.3 kg/m². Jauron 2013 prints ‘Potatoes (Irish) 10 pieces 1, 2, 3 12 24–36 100–140 30 lb.’ per 10 ft of row at 36 in between rows, 4.9 kg/m². Fontenot et al. 2007 prints ‘Potato, Irish: 200 lbs.’ per 100 ft of row at 36 in between rows, 3.3 kg/m². The page puts rows at least 36 to 42 inches apart. Fontenot et al. 2007 prints ‘Potato, Irish: 200 lbs.’ per 100 ft of row at 42 in between rows, 2.8 kg/m². Baldwin 2011 prints ‘Potatoes 200.00 26,000 298 298 60 1 12 60 8,712 8,712 100’ per 100 ft of row at 60 in between rows, 2.9 kg/m². The figure is the table's yield per 100 ft bed, 298 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 8 figures to the highest, 1.6 to 7.3 kg/m²",
  },
  'sweet-potato': {
    lowerKgPerM2: 1.221,
    upperKgPerM2: 3.255,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'fontenot2007-lsu-garden-yields',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Sweet potato 9-12 in 30-48 in 15 slips 8-12 lbs’ per 10 ft of row at 30 in between rows, 1.6 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Sweet potato 9-12 in 30-48 in 15 slips 8-12 lbs’ per 10 ft of row at 48 in between rows, 1.5 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Potatoes, sweet 10 lb.’ per 10 ft of row at 36 in between rows, 1.6 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 4. Upham et al. 2023 prints ‘Potatoes, sweet 10 lb.’ per 10 ft of row at 48 in between rows, 1.2 kg/m². Jauron 2013 prints ‘Potatoes (sweet) 10 sprouts 4 12–18 36–48 120–140 12 lb.’ per 10 ft of row at 36 in between rows, 2 kg/m². Jauron 2013 prints ‘Potatoes (sweet) 10 sprouts 4 12–18 36–48 120–140 12 lb.’ per 10 ft of row at 48 in between rows, 1.5 kg/m². Fontenot et al. 2007 prints ‘Potato, sweet: 200 lbs.’ per 100 ft of row at 36 in between rows, 3.3 kg/m². The page puts rows at least 36 to 42 inches apart. Fontenot et al. 2007 prints ‘Potato, sweet: 200 lbs.’ per 100 ft of row at 42 in between rows, 2.8 kg/m². Baldwin 2011 prints ‘Sweet potatoes 100.00 19,000 218 218 60 1 12 60 8,712 8,712 100’ per 100 ft of row at 60 in between rows, 2.1 kg/m². The figure is the table's yield per 100 ft bed, 218 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 9 figures to the highest, 1.2 to 3.3 kg/m²",
  },
  carrot: {
    lowerKgPerM2: 2.092,
    upperKgPerM2: 6.835,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'fontenot2007-lsu-garden-yields',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Carrots Thin to 1.5-2 in 6-12 in 1/20 oz seed 7-10 lbs’ per 10 ft of row at 6 in between rows, 6.8 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Carrots Thin to 1.5-2 in 6-12 in 1/20 oz seed 7-10 lbs’ per 10 ft of row at 12 in between rows, 4.9 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Carrots 10 lb.’ per 10 ft of row at 18 in between rows, 3.3 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. Jauron 2013 prints ‘Carrots ½ packet 1, 2, 3, 4, 5 2–3 12–18 60–80 10 lb.’ per 10 ft of row at 12 in between rows, 4.9 kg/m². Jauron 2013 prints ‘Carrots ½ packet 1, 2, 3, 4, 5 2–3 12–18 60–80 10 lb.’ per 10 ft of row at 18 in between rows, 3.3 kg/m². Fontenot et al. 2007 prints ‘Carrots: 150 lbs.’ per 100 ft of row at 36 in between rows, 2.4 kg/m². The page puts rows at least 36 to 42 inches apart. Fontenot et al. 2007 prints ‘Carrots: 150 lbs.’ per 100 ft of row at 42 in between rows, 2.1 kg/m². Baldwin 2011 prints ‘Carrots 0.17 26,000 99 298 60 3 2 12 26,136 156,816 1,800’ per 100 ft of row at 60 in between rows, 2.9 kg/m². The figure is the table's yield per 100 ft bed, 298 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 8 figures to the highest, 2.1 to 6.8 kg/m²",
  },
  beet: {
    lowerKgPerM2: 1.395,
    upperKgPerM2: 4.882,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'fontenot2007-lsu-garden-yields',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Beets 2-3 in 12-18 in 1/8 oz seed 8-10 lbs’ per 10 ft of row at 12 in between rows, 3.9 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Beets 2-3 in 12-18 in 1/8 oz seed 8-10 lbs’ per 10 ft of row at 18 in between rows, 3.3 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Beets 15 lb.’ per 10 ft of row at 18 in between rows, 4.9 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. Jauron 2013 prints ‘Beets ½ packet 1, 2, 3, 4 2–3 12–18 55–65 10 lb.’ per 10 ft of row at 12 in between rows, 4.9 kg/m². Jauron 2013 prints ‘Beets ½ packet 1, 2, 3, 4 2–3 12–18 55–65 10 lb.’ per 10 ft of row at 18 in between rows, 3.3 kg/m². Fontenot et al. 2007 prints ‘Beets: 100 lbs.’ per 100 ft of row at 36 in between rows, 1.6 kg/m². The page puts rows at least 36 to 42 inches apart. Fontenot et al. 2007 prints ‘Beets: 100 lbs.’ per 100 ft of row at 42 in between rows, 1.4 kg/m². Baldwin 2011 prints ‘Beets 0.75 25,000 96 287 60 3 4 12 26,136 78,408 900’ per 100 ft of row at 60 in between rows, 2.8 kg/m². The figure is the table's yield per 100 ft bed, 287 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 8 figures to the highest, 1.4 to 4.9 kg/m²",
  },
  radish: {
    lowerKgPerM2: 0.4185,
    upperKgPerM2: 2.929,
    tier: 'B',
    citations: ['jadrnicek2025-vce-426-331-planting-guide', 'fontenot2007-lsu-garden-yields'],
    derivation:
      'Jadrnicek et al. 2025 prints ‘Radish 3/4-1 in 6-12 in 1/8 oz seed 3-5 lbs’ per 10 ft of row at 6 in between rows, 2.9 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Radish 3/4-1 in 6-12 in 1/8 oz seed 3-5 lbs’ per 10 ft of row at 12 in between rows, 2.4 kg/m². Read as the high yield at the wide row spacing. Fontenot et al. 2007 prints ‘Radish: 30 lbs.’ per 100 ft of row at 36 in between rows, 0.49 kg/m². The page puts rows at least 36 to 42 inches apart. Fontenot et al. 2007 prints ‘Radish: 30 lbs.’ per 100 ft of row at 42 in between rows, 0.42 kg/m². The band runs from the lowest of the 4 figures to the highest, 0.42 to 2.9 kg/m²',
  },
  turnip: {
    lowerKgPerM2: 0.8984,
    upperKgPerM2: 3.906,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Turnips 2-3 in 12-24 in 1/8 oz seed 8-12 lbs’ per 10 ft of row at 12 in between rows, 3.9 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Turnips 2-3 in 12-24 in 1/8 oz seed 8-12 lbs’ per 10 ft of row at 24 in between rows, 2.9 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Turnip roots 5–10 lb.’ per 10 ft of row at 12 in between rows, 2.4 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 4. Read as the low yield at the narrow row spacing. Upham et al. 2023 prints ‘Turnip roots 5–10 lb.’ per 10 ft of row at 18 in between rows, 3.3 kg/m². Read as the high yield at the wide row spacing. Jauron 2013 prints ‘Turnips 1⁄8 packet 5, 6 2–3 15–18 60–90 10 lb.’ per 10 ft of row at 15 in between rows, 3.9 kg/m². Jauron 2013 prints ‘Turnips 1⁄8 packet 5, 6 2–3 15–18 60–90 10 lb.’ per 10 ft of row at 18 in between rows, 3.3 kg/m². Baldwin 2011 prints ‘Turnips 0.33 8,000 31 92 60 3 4 12 26,136 78,408 900’ per 100 ft of row at 60 in between rows, 0.9 kg/m². The figure is the table's yield per 100 ft bed, 92 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 7 figures to the highest, 0.9 to 3.9 kg/m²",
  },
  rutabaga: {
    lowerKgPerM2: 1.255,
    upperKgPerM2: 3.906,
    tier: 'B',
    citations: ['jadrnicek2025-vce-426-331-planting-guide', 'fontenot2007-lsu-garden-yields'],
    derivation:
      'Jadrnicek et al. 2025 prints ‘Rutabaga 3-6 in 12-30 in 1/8 oz seed 8-12 lbs’ per 10 ft of row at 12 in between rows, 3.9 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Rutabaga 3-6 in 12-30 in 1/8 oz seed 8-12 lbs’ per 10 ft of row at 30 in between rows, 2.3 kg/m². Read as the high yield at the wide row spacing. Fontenot et al. 2007 prints ‘Rutabaga: 90 lbs.’ per 100 ft of row at 36 in between rows, 1.5 kg/m². The page puts rows at least 36 to 42 inches apart. Fontenot et al. 2007 prints ‘Rutabaga: 90 lbs.’ per 100 ft of row at 42 in between rows, 1.3 kg/m². The band runs from the lowest of the 4 figures to the highest, 1.3 to 3.9 kg/m²',
  },
  parsnip: {
    lowerKgPerM2: 2.441,
    upperKgPerM2: 3.255,
    tier: 'B',
    citations: ['upham2023-ksu-mf315-planting-guide', 'jauron2013-isu-pm819-home-garden'],
    derivation:
      "Upham et al. 2023 prints ‘Parsnips 10 lb.’ per 10 ft of row at 18 in between rows, 3.3 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 4. Upham et al. 2023 prints ‘Parsnips 10 lb.’ per 10 ft of row at 24 in between rows, 2.4 kg/m². Jauron 2013 prints ‘Parsnips 1 packet 1, 2 3–4 18–24 120–140 10–12 lb.’ per 10 ft of row at 18 in between rows, 3.3 kg/m². Read as the low yield at the narrow row spacing. Jauron 2013 prints ‘Parsnips 1 packet 1, 2 3–4 18–24 120–140 10–12 lb.’ per 10 ft of row at 24 in between rows, 2.9 kg/m². Read as the high yield at the wide row spacing. The band runs from the lowest of the 4 figures to the highest, 2.4 to 3.3 kg/m²",
  },
  salsify: {
    lowerKgPerM2: 2.659,
    upperKgPerM2: 6.355,
    tier: 'B',
    citations: ['upham2023-ksu-mf315-planting-guide'],
    derivation:
      'Upham et al. 2023 prints ‘Salsify 10 lb.’ per 10 ft of row, read at the catalog’s 13 in between rows, 4.5 kg/m². With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 2.7 to 6.4 kg/m²',
  },
  burdock: {
    lowerKgPerM2: 0.6,
    upperKgPerM2: 3.9,
    tier: 'B',
    citations: ['prosea-arctium-lappa'],
    derivation:
      "Schmelzer et al. n.d. prints ‘Under experimental conditions in Germany, a 1-year old crop yielded 6 t of roots per hectare, giving 450 kg of inulin, and 7.5 t of dry stems, yielding 3 t of good quality cellulose.’ in metric tons per hectare, 0.6 kg/m². Roots of a crop in its first year, the year the catalog digs it. The entry doesn't say whether its root yields are fresh or dry. Schmelzer et al. n.d. prints ‘This is considerably higher than yields obtained in Japan, which are 13 t/ha.’ in metric tons per hectare, 1.3 kg/m². Root yields in Japan. Schmelzer et al. n.d. prints ‘In New Zealand, yields of A. lappa roots are as high as 39 t/ha under experimental conditions.’ in metric tons per hectare, 3.9 kg/m². The highest root yield the entry gives, from trials in New Zealand. The band runs from the lowest of the 3 figures to the highest, 0.6 to 3.9 kg/m²",
  },
  celeriac: {
    lowerKgPerM2: 1.401,
    upperKgPerM2: 3.349,
    tier: 'B',
    citations: ['upham2023-ksu-mf315-planting-guide'],
    derivation:
      'Upham et al. 2023 prints ‘Celeriac 6 lb.’ per 10 ft of row, read at the catalog’s 15 in between rows, 2.4 kg/m². With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 1.4 to 3.3 kg/m²',
  },
  kohlrabi: {
    lowerKgPerM2: 1.046,
    upperKgPerM2: 3.125,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'fontenot2007-lsu-garden-yields',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Kohlrabi 4-6 in 12-36 in 30 transplants 4-8 lbs’ per 10 ft of row at 12 in between rows, 2 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Kohlrabi 4-6 in 12-36 in 30 transplants 4-8 lbs’ per 10 ft of row at 36 in between rows, 1.3 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Kohlrabi 7.5 lb.’ per 10 ft of row at 18 in between rows, 2.4 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. Upham et al. 2023 prints ‘Kohlrabi 7.5 lb.’ per 10 ft of row at 24 in between rows, 1.8 kg/m². Jauron 2013 prints ‘Kohlrabi 1⁄8 packet 1, 2, 3 4–6 15–18 50–60 8 lb.’ per 10 ft of row at 15 in between rows, 3.1 kg/m². Jauron 2013 prints ‘Kohlrabi 1⁄8 packet 1, 2, 3 4–6 15–18 50–60 8 lb.’ per 10 ft of row at 18 in between rows, 2.6 kg/m². Fontenot et al. 2007 prints ‘Kohlrabi: 75 lbs.’ per 100 ft of row at 36 in between rows, 1.2 kg/m². The page puts rows at least 36 to 42 inches apart. Fontenot et al. 2007 prints ‘Kohlrabi: 75 lbs.’ per 100 ft of row at 42 in between rows, 1 kg/m². Baldwin 2011 prints ‘Kohlrabi 0.50 12,000 46 138 60 3 60 12 26,136 5,227 60’ per 100 ft of row at 60 in between rows, 1.3 kg/m². The figure is the table's yield per 100 ft bed, 138 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 9 figures to the highest, 1 to 3.1 kg/m²",
  },
  ginger: {
    lowerKgPerM2: 1.912,
    upperKgPerM2: 4.568,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","720","\'01657","Ginger, raw","5412","Yield","2024","2024","kg/ha","32399.200000","E",’ in kilograms per hectare, 3.2 kg/m². FAOSTAT flags the 2024 figure E, \'Estimated value\'. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 1.9 to 4.6 kg/m²',
  },
  'onion-bulb': {
    lowerKgPerM2: 2.441,
    upperKgPerM2: 4.882,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'fontenot2007-lsu-garden-yields',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Onions (bulbing) 2-4 in 12-18 in 60 transplants 7-10 lbs’ per 10 ft of row at 12 in between rows, 3.4 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Onions (bulbing) 2-4 in 12-18 in 60 transplants 7-10 lbs’ per 10 ft of row at 18 in between rows, 3.3 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Onions (plants or sets) 10 lb.’ per 10 ft of row at 12 in between rows, 4.9 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. Upham et al. 2023 prints ‘Onions (plants or sets) 10 lb.’ per 10 ft of row at 24 in between rows, 2.4 kg/m². Jauron 2013 prints ‘Onion sets 60 sets 1, 2, 3 2–3 12–18 90–100 10 lb.’ per 10 ft of row at 12 in between rows, 4.9 kg/m². Jauron 2013 prints ‘Onion sets 60 sets 1, 2, 3 2–3 12–18 90–100 10 lb.’ per 10 ft of row at 18 in between rows, 3.3 kg/m². Fontenot et al. 2007 prints ‘Onions (dry): 220 lbs.’ per 100 ft of row at 36 in between rows, 3.6 kg/m². The page puts rows at least 36 to 42 inches apart. Fontenot et al. 2007 prints ‘Onions (dry): 220 lbs.’ per 100 ft of row at 42 in between rows, 3.1 kg/m². Baldwin 2011 prints ‘Storage onions 0.50 35,000 80 402 60 5 6 12 43,560 87,120 1,000’ per 100 ft of row at 60 in between rows, 3.9 kg/m². The figure is the table's yield per 100 ft bed, 402 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 9 figures to the highest, 2.4 to 4.9 kg/m²",
  },
  shallot: {
    lowerKgPerM2: 3.781,
    upperKgPerM2: 9.037,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","403","\'01253.02","Onions and shallots, dry (excluding dehydrated)","5412","Yield","2024","2024","kg/ha","64092.700000","A",’ in kilograms per hectare, 6.4 kg/m². One item covers dry onions and shallots, and the US figure is mostly onions. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 3.8 to 9 kg/m²',
  },
  garlic: {
    lowerKgPerM2: 0.5566,
    upperKgPerM2: 1.302,
    tier: 'B',
    citations: ['upham2023-ksu-mf315-planting-guide', 'baldwin2011-cefs-vegetable-planting-guide'],
    derivation:
      "Upham et al. 2023 prints ‘Garlic 4 lb.’ per 10 ft of row at 18 in between rows, 1.3 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. Upham et al. 2023 prints ‘Garlic 4 lb.’ per 10 ft of row at 36 in between rows, 0.65 kg/m². Baldwin 2011 prints ‘Garlic 160.00 5,000 11 57 60 5 6 12 43,560 87,120 1,000’ per 100 ft of row at 60 in between rows, 0.56 kg/m². The figure is the table's yield per 100 ft bed, 57 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 3 figures to the highest, 0.56 to 1.3 kg/m²",
  },
  leek: {
    lowerKgPerM2: 1.953,
    upperKgPerM2: 2.441,
    tier: 'B',
    citations: ['jadrnicek2025-vce-426-331-planting-guide'],
    derivation:
      'Jadrnicek et al. 2025 prints ‘Leeks 4-6 in 12-30 in 1/10 oz seed 5-10 lbs’ per 10 ft of row at 12 in between rows, 2.4 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Leeks 4-6 in 12-30 in 1/10 oz seed 5-10 lbs’ per 10 ft of row at 30 in between rows, 2 kg/m². Read as the high yield at the wide row spacing. The band runs from the lowest of the 2 figures to the highest, 2 to 2.4 kg/m²',
  },
  scallion: {
    lowerKgPerM2: 0.5934,
    upperKgPerM2: 1.418,
    tier: 'B',
    citations: ['baldwin2011-cefs-vegetable-planting-guide'],
    derivation:
      "Baldwin 2011 prints ‘Green onions 0.50 9,000 34 103 60 3 4 12 26,136 78,408 900’ per 100 ft of row at 60 in between rows, 1 kg/m². The figure is the table's yield per 100 ft bed, 103 lbs, at its bed spacing of 60 in. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.59 to 1.4 kg/m²",
  },
  'lettuce-leaf': {
    lowerKgPerM2: 1.221,
    upperKgPerM2: 2.803,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Lettuce, baby salad 0.2-0.4 in 6-12 in 1/4 oz seed 2-4 lbs’ per 10 ft of row at 6 in between rows, 2 kg/m². The row is Lettuce, baby salad: leaf lettuce cut young. Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Lettuce, baby salad 0.2-0.4 in 6-12 in 1/4 oz seed 2-4 lbs’ per 10 ft of row at 12 in between rows, 2 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Lettuce, leaf 5 lb.’ per 10 ft of row at 18 in between rows, 1.6 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. Upham et al. 2023 prints ‘Lettuce, leaf 5 lb.’ per 10 ft of row at 24 in between rows, 1.2 kg/m². Jauron 2013 prints ‘Lettuce (leaf) 1 packet 1, 2, 3, 6 2–3 12–15 40–60 5 lb.’ per 10 ft of row at 12 in between rows, 2.4 kg/m². Jauron 2013 prints ‘Lettuce (leaf) 1 packet 1, 2, 3, 6 2–3 12–15 40–60 5 lb.’ per 10 ft of row at 15 in between rows, 2 kg/m². Baldwin 2011 prints ‘Lettuce 0.13 25,000 96 287 60 3 9 12 26,136 34,848 400’ per 100 ft of row at 60 in between rows, 2.8 kg/m². The row is Lettuce, head or leaf unsaid. The figure is the table's yield per 100 ft bed, 287 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 7 figures to the highest, 1.2 to 2.8 kg/m²",
  },
  'lettuce-head': {
    lowerKgPerM2: 1.172,
    upperKgPerM2: 2.803,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Lettuce, head 6-10 in 10-18 in 20 transplants 2-4 lbs’ per 10 ft of row at 10 in between rows, 1.2 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Lettuce, head 6-10 in 10-18 in 20 transplants 2-4 lbs’ per 10 ft of row at 18 in between rows, 1.3 kg/m². Read as the high yield at the wide row spacing. Baldwin 2011 prints ‘Lettuce 0.13 25,000 96 287 60 3 9 12 26,136 34,848 400’ per 100 ft of row at 60 in between rows, 2.8 kg/m². The row is Lettuce, head or leaf unsaid. The figure is the table's yield per 100 ft bed, 287 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 3 figures to the highest, 1.2 to 2.8 kg/m²",
  },
  spinach: {
    lowerKgPerM2: 0.558,
    upperKgPerM2: 3.906,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'fontenot2007-lsu-garden-yields',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Spinach 0.5-1 in thin to 4 in 6-12 in 1/8 oz seed 4-6 lbs’ per 10 ft of row at 6 in between rows, 3.9 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Spinach 0.5-1 in thin to 4 in 6-12 in 1/8 oz seed 4-6 lbs’ per 10 ft of row at 12 in between rows, 2.9 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Spinach 4–5 lb.’ per 10 ft of row at 12 in between rows, 2 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 4. Read as the low yield at the narrow row spacing. Upham et al. 2023 prints ‘Spinach 4–5 lb.’ per 10 ft of row at 18 in between rows, 1.6 kg/m². Read as the high yield at the wide row spacing. Jauron 2013 prints ‘Spinach 1 packet 1, 2, 3, 6 3 12–18 50–60 5 lb.’ per 10 ft of row at 12 in between rows, 2.4 kg/m². Jauron 2013 prints ‘Spinach 1 packet 1, 2, 3, 6 3 12–18 50–60 5 lb.’ per 10 ft of row at 18 in between rows, 1.6 kg/m². Fontenot et al. 2007 prints ‘Spinach: 40 lbs.’ per 100 ft of row at 36 in between rows, 0.65 kg/m². The page puts rows at least 36 to 42 inches apart. Fontenot et al. 2007 prints ‘Spinach: 40 lbs.’ per 100 ft of row at 42 in between rows, 0.56 kg/m². Baldwin 2011 prints ‘Spinach 1.00 8,000 23 92 60 4 4 12 34,848 104,544 1,200’ per 100 ft of row at 60 in between rows, 0.9 kg/m². The figure is the table's yield per 100 ft bed, 92 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 9 figures to the highest, 0.56 to 3.9 kg/m²",
  },
  'swiss-chard': {
    lowerKgPerM2: 1.831,
    upperKgPerM2: 4.687,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Chard, Swiss 6-12 in 18-30 in 1/5 oz seed 8-12 lbs’ per 10 ft of row at 18 in between rows, 2.6 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Chard, Swiss 6-12 in 18-30 in 1/5 oz seed 8-12 lbs’ per 10 ft of row at 30 in between rows, 2.3 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Chard, Swiss 7.5 lb.’ per 10 ft of row at 18 in between rows, 2.4 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 4. Upham et al. 2023 prints ‘Chard, Swiss 7.5 lb.’ per 10 ft of row at 24 in between rows, 1.8 kg/m². Jauron 2013 prints ‘Swiss chard 8 plants 1, 2, 3 6–8 15–18 60–75 12 lb.’ per 10 ft of row at 15 in between rows, 4.7 kg/m². Jauron 2013 prints ‘Swiss chard 8 plants 1, 2, 3 6–8 15–18 60–75 12 lb.’ per 10 ft of row at 18 in between rows, 3.9 kg/m². Baldwin 2011 prints ‘Swiss chard 0.33 20,000 115 230 60 2 12 24 17,424 17,424 200’ per 100 ft of row at 60 in between rows, 2.2 kg/m². The figure is the table's yield per 100 ft bed, 230 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 7 figures to the highest, 1.8 to 4.7 kg/m²",
  },
  kale: {
    lowerKgPerM2: 0.651,
    upperKgPerM2: 3.359,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Collards, kale 12-24 in 18-36 in 10 transplants 4-8 lbs’ per 10 ft of row at 18 in between rows, 1.3 kg/m². One row, Collards, kale, covers both crops. Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Collards, kale 12-24 in 18-36 in 10 transplants 4-8 lbs’ per 10 ft of row at 36 in between rows, 1.3 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Collards and kale 10 lb.’ per 10 ft of row at 36 in between rows, 1.6 kg/m². One row, Collards and kale, covers both crops. The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. Jauron 2013 prints ‘Kale 1 packet 1, 6 8–12 18–24 60–70 2–5 lb.’ per 10 ft of row at 18 in between rows, 0.65 kg/m². Read as the low yield at the narrow row spacing. Jauron 2013 prints ‘Kale 1 packet 1, 6 8–12 18–24 60–70 2–5 lb.’ per 10 ft of row at 24 in between rows, 1.2 kg/m². Read as the high yield at the wide row spacing. Baldwin 2011 prints ‘Kale 0.50 30,000 172 344 60 2 12 18 17,424 17,424 200’ per 100 ft of row at 60 in between rows, 3.4 kg/m². The figure is the table's yield per 100 ft bed, 344 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 6 figures to the highest, 0.65 to 3.4 kg/m²",
  },
  collards: {
    lowerKgPerM2: 1.302,
    upperKgPerM2: 2.848,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'fontenot2007-lsu-garden-yields',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Collards, kale 12-24 in 18-36 in 10 transplants 4-8 lbs’ per 10 ft of row at 18 in between rows, 1.3 kg/m². One row, Collards, kale, covers both crops. Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Collards, kale 12-24 in 18-36 in 10 transplants 4-8 lbs’ per 10 ft of row at 36 in between rows, 1.3 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Collards and kale 10 lb.’ per 10 ft of row at 36 in between rows, 1.6 kg/m². One row, Collards and kale, covers both crops. The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. Fontenot et al. 2007 prints ‘Collards: 175 lbs.’ per 100 ft of row at 36 in between rows, 2.8 kg/m². The page puts rows at least 36 to 42 inches apart. Fontenot et al. 2007 prints ‘Collards: 175 lbs.’ per 100 ft of row at 42 in between rows, 2.4 kg/m². Baldwin 2011 prints ‘Collards 0.50 15,000 86 172 60 2 18 18 17,424 11,616 133’ per 100 ft of row at 60 in between rows, 1.7 kg/m². The figure is the table's yield per 100 ft bed, 172 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 6 figures to the highest, 1.3 to 2.8 kg/m²",
  },
  'mustard-greens': {
    lowerKgPerM2: 0.9765,
    upperKgPerM2: 3.255,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Mustard 1-2 in thin-6 in 18-30 in 1/10 oz seed 3-6 lbs’ per 10 ft of row at 18 in between rows, 0.98 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Mustard 1-2 in thin-6 in 18-30 in 1/10 oz seed 3-6 lbs’ per 10 ft of row at 30 in between rows, 1.2 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Mustard 10 lb.’ per 10 ft of row at 18 in between rows, 3.3 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. Upham et al. 2023 prints ‘Mustard 10 lb.’ per 10 ft of row at 24 in between rows, 2.4 kg/m². Jauron 2013 prints ‘Mustard 1 packet 1, 2, 3, 6 6–8 12–18 40–60 4–8 lb.’ per 10 ft of row at 12 in between rows, 2 kg/m². Read as the low yield at the narrow row spacing. Jauron 2013 prints ‘Mustard 1 packet 1, 2, 3, 6 6–8 12–18 40–60 4–8 lb.’ per 10 ft of row at 18 in between rows, 2.6 kg/m². Read as the high yield at the wide row spacing. Baldwin 2011 prints ‘Mustard greens 0.25 12,000 69 138 60 2 12 18 17,424 17,424 200’ per 100 ft of row at 60 in between rows, 1.3 kg/m². The figure is the table's yield per 100 ft bed, 138 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 7 figures to the highest, 0.98 to 3.3 kg/m²",
  },
  arugula: {
    lowerKgPerM2: 0.4609,
    upperKgPerM2: 1.101,
    tier: 'B',
    citations: ['baldwin2011-cefs-vegetable-planting-guide'],
    derivation:
      "Baldwin 2011 prints ‘Arugula 0.33 7,000 27 80 60 3 2 12 26,136 156,816 1,800’ per 100 ft of row at 60 in between rows, 0.78 kg/m². The figure is the table's yield per 100 ft bed, 80 lbs, at its bed spacing of 60 in. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.46 to 1.1 kg/m²",
  },
  mizuna: {
    lowerKgPerM2: 0.4609,
    upperKgPerM2: 1.101,
    tier: 'B',
    citations: ['baldwin2011-cefs-vegetable-planting-guide'],
    derivation:
      "Baldwin 2011 prints ‘Mizuna 0.33 7,000 27 80 60 3 2 12 26,136 156,816 1,800’ per 100 ft of row at 60 in between rows, 0.78 kg/m². The figure is the table's yield per 100 ft bed, 80 lbs, at its bed spacing of 60 in. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.46 to 1.1 kg/m²",
  },
  tatsoi: {
    lowerKgPerM2: 0.5859,
    upperKgPerM2: 1.4,
    tier: 'B',
    citations: ['courtens2025-sare-ne-manual-tatsoi'],
    derivation:
      "Courtens 2025 prints ‘An average of 0.2 lbs. per row foot’ per 1 ft of row, read at the catalog’s 12 in between rows, 0.99 kg/m². The manual sets 3 rows a bed at 5 inches in the row and prints no between-row spacing, so the catalog's stands in. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.59 to 1.4 kg/m²",
  },
  'bok-choy': {
    lowerKgPerM2: 1.486,
    upperKgPerM2: 3.552,
    tier: 'B',
    citations: ['baldwin2011-cefs-vegetable-planting-guide'],
    derivation:
      "Baldwin 2011 prints ‘Pac choi 0.13 22,500 129 258 60 2 12 18 17,424 17,424 200’ per 100 ft of row at 60 in between rows, 2.5 kg/m². The figure is the table's yield per 100 ft bed, 258 lbs, at its bed spacing of 60 in. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 1.5 to 3.6 kg/m²",
  },
  endive: {
    lowerKgPerM2: 1.953,
    upperKgPerM2: 3.606,
    tier: 'B',
    citations: ['jauron2013-isu-pm819-home-garden', 'faostat-2025-qcl-crop-production'],
    derivation:
      'Jauron 2013 prints ‘Endive 1 packet 1 8–12 12–18 65–85 6 lb.’ per 10 ft of row at 12 in between rows, 2.9 kg/m². Jauron 2013 prints ‘Endive 1 packet 1 8–12 12–18 65–85 6 lb.’ per 10 ft of row at 18 in between rows, 2 kg/m². FAO 2025 prints ‘"231","\'840","United States of America","372","\'01214","Lettuce and chicory","5412","Yield","2024","2024","kg/ha","36063.100000","A",’ in kilograms per hectare, 3.6 kg/m². One item, Lettuce and chicory, covers lettuce, endive and chicory, and the US figure is mostly lettuce. The band runs from the lowest of the 3 figures to the highest, 2 to 3.6 kg/m²',
  },
  radicchio: {
    lowerKgPerM2: 2.128,
    upperKgPerM2: 5.085,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","372","\'01214","Lettuce and chicory","5412","Yield","2024","2024","kg/ha","36063.100000","A",’ in kilograms per hectare, 3.6 kg/m². One item, Lettuce and chicory, covers lettuce, endive and chicory, and the US figure is mostly lettuce. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 2.1 to 5.1 kg/m²',
  },
  celery: {
    lowerKgPerM2: 1.953,
    upperKgPerM2: 6.333,
    tier: 'B',
    citations: ['jauron2013-isu-pm819-home-garden', 'usda-nass-2025-vegetables-2024-summary'],
    derivation:
      'Jauron 2013 prints ‘Celery 20 plants 2, 5 6–8 24–30 120–150 8–13 lb.’ per 10 ft of row at 24 in between rows, 2 kg/m². Read as the low yield at the narrow row spacing. Jauron 2013 prints ‘Celery 20 plants 2, 5 6–8 24–30 120–150 8–13 lb.’ per 10 ft of row at 30 in between rows, 2.5 kg/m². Read as the high yield at the wide row spacing. USDA National Agricultural Statistics Service 2025 prints ‘Celery for Fresh Market and Processing [...] United States [...] 535.0 520.0 565.0 14,712.5 14,196.0 14,916.0’ in hundredweight per acre, 6.3 kg/m². The 2024 figure, the third of the three years printed. The band runs from the lowest of the 3 figures to the highest, 2 to 6.3 kg/m²',
  },
  'nz-spinach': {
    lowerKgPerM2: 1.77,
    upperKgPerM2: 4.23,
    tier: 'B',
    citations: ['prosea-tetragonia-tetragonioides'],
    derivation:
      "Siemonsma n.d. prints ‘Yield can be 1.5 kg/plant or 30 t/ha.’ in metric tons per hectare, 3 kg/m². Harvested shoots, as the entry's Husbandry section says of the same 30 t/ha. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 1.8 to 4.2 kg/m²",
  },
  'malabar-spinach': {
    lowerKgPerM2: 2.441,
    upperKgPerM2: 5,
    tier: 'B',
    citations: ['uky-2017-malabar-spinach', 'prosea-basella-alba'],
    derivation:
      "Ernst 2017 prints ‘A small-scale (100-foot row) production budget estimate was developed for Malabar spinach using 2017 input costs. [...] A total production value of $300 (50 to 75 marketable pounds at $4 to $6 per pound)’ per 100 ft of row at 12 in between rows, 2.4 kg/m². Marketable pounds from the profile's budget for a 100-foot row, read at the rows spaced 1 foot apart its planting section gives. Ernst 2017 prints ‘A small-scale (100-foot row) production budget estimate was developed for Malabar spinach using 2017 input costs. [...] A total production value of $300 (50 to 75 marketable pounds at $4 to $6 per pound)’ per 100 ft of row at 12 in between rows, 3.7 kg/m². Rahmansyah n.d. prints ‘Commercially grown crops may yield approximately 50 t/ha per year.’ in metric tons per hectare, 5 kg/m². A year of cut shoots from a commercial crop. The band runs from the lowest of the 3 figures to the highest, 2.4 to 5 kg/m²",
  },
  orach: {
    lowerKgPerM2: 1.062,
    upperKgPerM2: 2.538,
    tier: 'B',
    citations: ['rinchen2018-ladakh-leafy-vegetables'],
    derivation:
      "Rinchen et al. 2018 prints ‘The highest yield was recorded for A. hortensis (1.80±0.06 kg/m2).’ in kilograms per square meter, 1.8 kg/m². Leaves cut a few centimeters above the ground at Leh, Ladakh. The paper doesn't say fresh or dry. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 1.1 to 2.5 kg/m²",
  },
  purslane: {
    lowerKgPerM2: 1.2,
    upperKgPerM2: 5,
    tier: 'B',
    citations: ['prosea-portulaca-oleracea'],
    derivation:
      'Susiarti n.d. prints ‘In the tropics yields of 12-17 t/ha have been reported.’ in metric tons per hectare, 1.2 kg/m². The low end of the yields reported in the tropics. Susiarti n.d. prints ‘In the tropics yields of 12-17 t/ha have been reported.’ in metric tons per hectare, 1.7 kg/m². The high end of the same range. Susiarti n.d. prints ‘Top yields in Europe are about 50 t/ha per crop’ in metric tons per hectare, 5 kg/m². The top yield of a crop in Europe, cut two or three times. The band runs from the lowest of the 3 figures to the highest, 1.2 to 5 kg/m²',
  },
  cabbage: {
    lowerKgPerM2: 2.441,
    upperKgPerM2: 4.069,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Cabbage 12-18 in 18-36 in 10 transplants 10-25 lbs’ per 10 ft of row at 18 in between rows, 3.3 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Cabbage 12-18 in 18-36 in 10 transplants 10-25 lbs’ per 10 ft of row at 36 in between rows, 4.1 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Cabbage 15 lb.’ per 10 ft of row at 36 in between rows, 2.4 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. Baldwin 2011 prints ‘Cabbage 0.25 35,000 201 402 60 2 18 18 17,424 11,616 133’ per 100 ft of row at 60 in between rows, 3.9 kg/m². The figure is the table's yield per 100 ft bed, 402 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 4 figures to the highest, 2.4 to 4.1 kg/m²",
  },
  broccoli: {
    lowerKgPerM2: 0.8984,
    upperKgPerM2: 2.441,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Broccoli 12-24 in 18-36 in 10 transplants 4-6 lbs’ per 10 ft of row at 18 in between rows, 1.3 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Broccoli 12-24 in 18-36 in 10 transplants 4-6 lbs’ per 10 ft of row at 36 in between rows, 0.98 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Broccoli 10 lb.’ per 10 ft of row at 36 in between rows, 1.6 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. Jauron 2013 prints ‘Broccoli 5–7 plants 1, 2, 5 18–24 24–36 60–80 10 lb.’ per 10 ft of row at 24 in between rows, 2.4 kg/m². Jauron 2013 prints ‘Broccoli 5–7 plants 1, 2, 5 18–24 24–36 60–80 10 lb.’ per 10 ft of row at 36 in between rows, 1.6 kg/m². Baldwin 2011 prints ‘Broccoli 0.25 8,000 46 92 60 2 18 18 17,424 11,616 133’ per 100 ft of row at 60 in between rows, 0.9 kg/m². The figure is the table's yield per 100 ft bed, 92 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 6 figures to the highest, 0.9 to 2.4 kg/m²",
  },
  cauliflower: {
    lowerKgPerM2: 1.455,
    upperKgPerM2: 2.441,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Cauliflower 12-24 in 24-36 in 10 transplants 8-10 lbs’ per 10 ft of row at 24 in between rows, 2 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Cauliflower 12-24 in 24-36 in 10 transplants 8-10 lbs’ per 10 ft of row at 36 in between rows, 1.6 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Cauliflower 10 lb.’ per 10 ft of row at 36 in between rows, 1.6 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. Jauron 2013 prints ‘Cauliflower 5–10 plants 1, 2, 5 18–24 24–36 60–80 10 lb.’ per 10 ft of row at 24 in between rows, 2.4 kg/m². Jauron 2013 prints ‘Cauliflower 5–10 plants 1, 2, 5 18–24 24–36 60–80 10 lb.’ per 10 ft of row at 36 in between rows, 1.6 kg/m². Baldwin 2011 prints ‘Cauliflower 0.17 13,000 75 149 60 2 18 18 17,424 11,616 133’ per 100 ft of row at 60 in between rows, 1.5 kg/m². The figure is the table's yield per 100 ft bed, 149 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 6 figures to the highest, 1.5 to 2.4 kg/m²",
  },
  'brussels-sprouts': {
    lowerKgPerM2: 0.5859,
    upperKgPerM2: 1.221,
    tier: 'B',
    citations: ['jadrnicek2025-vce-426-331-planting-guide', 'upham2023-ksu-mf315-planting-guide'],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Brussels sprouts 18-24 in 30-36 in 7 transplants 3-5 lbs’ per 10 ft of row at 30 in between rows, 0.59 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Brussels sprouts 18-24 in 30-36 in 7 transplants 3-5 lbs’ per 10 ft of row at 36 in between rows, 0.81 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Brussels sprouts 7.5 lb.’ per 10 ft of row at 36 in between rows, 1.2 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. The band runs from the lowest of the 3 figures to the highest, 0.59 to 1.2 kg/m²",
  },
  'napa-cabbage': {
    lowerKgPerM2: 4.882,
    upperKgPerM2: 6.51,
    tier: 'B',
    citations: ['jadrnicek2025-vce-426-331-planting-guide'],
    derivation:
      'Jadrnicek et al. 2025 prints ‘Cabbage, Chinese 4-30 in 18-36 in 10 transplants 20-30 lbs’ per 10 ft of row at 18 in between rows, 6.5 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Cabbage, Chinese 4-30 in 18-36 in 10 transplants 20-30 lbs’ per 10 ft of row at 36 in between rows, 4.9 kg/m². Read as the high yield at the wide row spacing. The band runs from the lowest of the 2 figures to the highest, 4.9 to 6.5 kg/m²',
  },
  romanesco: {
    lowerKgPerM2: 1.034,
    upperKgPerM2: 2.47,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","393","\'01213","Cauliflowers and broccoli","5412","Yield","2024","2024","kg/ha","17521.100000","A",’ in kilograms per hectare, 1.8 kg/m². One item, Cauliflowers and broccoli, covers the cauliflower and broccoli group that romanesco belongs to. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 1 to 2.5 kg/m²',
  },
  basil: {
    lowerKgPerM2: 0.7951,
    upperKgPerM2: 1.9,
    tier: 'B',
    citations: ['baldwin2011-cefs-vegetable-planting-guide'],
    derivation:
      "Baldwin 2011 prints ‘Basil 0.01 12,000 46 138 60 3 12 12 26,136 26,136 300’ per 100 ft of row at 60 in between rows, 1.3 kg/m². The figure is the table's yield per 100 ft bed, 138 lbs, at its bed spacing of 60 in. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.8 to 1.9 kg/m²",
  },
  stevia: {
    lowerKgPerM2: 0.3,
    upperKgPerM2: 0.35,
    tier: 'B',
    basis: 'dried leaf',
    citations: ['tnau-stevia-medicinal-crops'],
    derivation:
      'Tamil Nadu Agricultural University n.d. prints ‘An estimated 3-3.5t/ha dry green leaves are obtained from three-four cutting of every year.’ in metric tons per hectare, 0.3 kg/m². Dry leaf, from a year of three or four cuttings in Tamil Nadu. Tamil Nadu Agricultural University n.d. prints ‘An estimated 3-3.5t/ha dry green leaves are obtained from three-four cutting of every year.’ in metric tons per hectare, 0.35 kg/m². Dry leaf, the high end of the same range. The band runs from the lowest of the 2 figures to the highest, 0.3 to 0.35 kg/m²',
  },
  parsley: {
    lowerKgPerM2: 0.2441,
    upperKgPerM2: 1.49,
    tier: 'B',
    citations: [
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
      'baldwin2011-cefs-vegetable-planting-guide',
    ],
    derivation:
      "Upham et al. 2023 prints ‘Parsley 3 lb.’ per 10 ft of row, read at the catalog’s 12 in between rows, 1.5 kg/m². Jauron 2013 prints ‘Parsley 1 packet 1, 2, 3 4–6 12–18 75–90 1⁄2–1 lb.’ per 10 ft of row at 12 in between rows, 0.24 kg/m². Read as the low yield at the narrow row spacing. Jauron 2013 prints ‘Parsley 1 packet 1, 2, 3 4–6 12–18 75–90 1⁄2–1 lb.’ per 10 ft of row at 18 in between rows, 0.33 kg/m². Read as the high yield at the wide row spacing. Baldwin 2011 prints ‘Parsley 0.10 8,000 31 92 60 3 6 12 26,136 52,272 600’ per 100 ft of row at 60 in between rows, 0.9 kg/m². The figure is the table's yield per 100 ft bed, 92 lbs, at its bed spacing of 60 in. The band runs from the lowest of the 4 figures to the highest, 0.24 to 1.5 kg/m²",
  },
  cilantro: {
    lowerKgPerM2: 1.193,
    upperKgPerM2: 2.85,
    tier: 'B',
    citations: ['baldwin2011-cefs-vegetable-planting-guide'],
    derivation:
      "Baldwin 2011 prints ‘Cilantro 0.25 18,000 52 207 60 4 6 8 34,848 69,696 800’ per 100 ft of row at 60 in between rows, 2 kg/m². The figure is the table's yield per 100 ft bed, 207 lbs, at its bed spacing of 60 in. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 1.2 to 2.9 kg/m²",
  },
  dill: {
    lowerKgPerM2: 1.325,
    upperKgPerM2: 3.167,
    tier: 'B',
    citations: ['baldwin2011-cefs-vegetable-planting-guide'],
    derivation:
      "Baldwin 2011 prints ‘Dill 0.25 20,000 57 230 60 4 4 8 34,848 104,544 1,200’ per 100 ft of row at 60 in between rows, 2.2 kg/m². The figure is the table's yield per 100 ft bed, 230 lbs, at its bed spacing of 60 in. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 1.3 to 3.2 kg/m²",
  },
  caraway: {
    lowerKgPerM2: 0.1,
    upperKgPerM2: 0.18,
    tier: 'B',
    basis: 'seed',
    citations: ['prosea-carum-carvi', 'alberta2016-agdex-147-20-4-caraway'],
    derivation:
      "Toxopeus et al. n.d. prints ‘Yields in the Netherlands are in the order of 1.0-1.8 t/ha.’ in metric tons per hectare, 0.1 kg/m². Seed, the dried fruit the crop is grown for, in the Netherlands. Toxopeus et al. n.d. prints ‘Yields in the Netherlands are in the order of 1.0-1.8 t/ha.’ in metric tons per hectare, 0.18 kg/m². The high end of the same range. Laflamme et al. 2016 prints ‘Seed yields range from a 100 or so kilograms per acre the first year to over 500 kg (1,000 lb) per acre (1,120 kg/ha) for the next year or two over all the growing areas of Alberta.’ in pounds per acre, 0.11 kg/m². Seed in the second and third years of the biennial crop in Alberta. The sentence's 1,120 kg/ha is the same yield, and its 500 kg per acre matches neither. The record takes the seed years' figure, and the sentence gives about 100 kg per acre for the first year. The band runs from the lowest of the 3 figures to the highest, 0.1 to 0.18 kg/m²",
  },
  oregano: {
    lowerKgPerM2: 0.38,
    upperKgPerM2: 0.5,
    tier: 'B',
    basis: 'dried leaf',
    citations: ['prosea-origanum'],
    derivation:
      'de Guzman et al. n.d. prints ‘In oregano, yield of dried leaves may range from 2.6-3.2 t/ha and 3.8-5.0 t/ha for the first and second year of cultivation, respectively.’ in metric tons per hectare, 0.38 kg/m². Dried leaves in the second year, from the perennial once established. The first year gives 2.6-3.2 t/ha. de Guzman et al. n.d. prints ‘In oregano, yield of dried leaves may range from 2.6-3.2 t/ha and 3.8-5.0 t/ha for the first and second year of cultivation, respectively.’ in metric tons per hectare, 0.5 kg/m². Dried leaves, the high end of the second year. The band runs from the lowest of the 2 figures to the highest, 0.38 to 0.5 kg/m²',
  },
  tarragon: {
    lowerKgPerM2: 0.5,
    upperKgPerM2: 0.6,
    tier: 'B',
    citations: ['prosea-artemisia-dracunculus'],
    derivation:
      'de Guzman et al. n.d. prints ‘Commercial plantations outside South-East Asia show an average fresh herb yield of 2.5-3.7 t/ha in the first year and 5-6 t/ha in the second year of planting.’ in metric tons per hectare, 0.5 kg/m². Fresh herb in the second year, from the perennial once established. The first year gives 2.5-3.7 t/ha. de Guzman et al. n.d. prints ‘Commercial plantations outside South-East Asia show an average fresh herb yield of 2.5-3.7 t/ha in the first year and 5-6 t/ha in the second year of planting.’ in metric tons per hectare, 0.6 kg/m². Fresh herb, the high end of the second year. The band runs from the lowest of the 2 figures to the highest, 0.5 to 0.6 kg/m²',
  },
  marjoram: {
    lowerKgPerM2: 0.14,
    upperKgPerM2: 0.34,
    tier: 'B',
    basis: 'dried leaf',
    citations: ['prosea-origanum'],
    derivation:
      'de Guzman et al. n.d. prints ‘In a 2-year cycle the yield of dried leaves of marjoram varies from 1.4-3.4 t/ha for the first year and 2.8-5.2 t/ha for the second year of cultivation.’ in metric tons per hectare, 0.14 kg/m². Dried leaves in the first year. The second year of the cycle gives 2.8-5.2 t/ha. de Guzman et al. n.d. prints ‘In a 2-year cycle the yield of dried leaves of marjoram varies from 1.4-3.4 t/ha for the first year and 2.8-5.2 t/ha for the second year of cultivation.’ in metric tons per hectare, 0.34 kg/m². Dried leaves, the high end of the first year. The band runs from the lowest of the 2 figures to the highest, 0.14 to 0.34 kg/m²',
  },
  'fennel-bulb': {
    lowerKgPerM2: 1.653,
    upperKgPerM2: 3.952,
    tier: 'B',
    citations: ['baldwin2011-cefs-vegetable-planting-guide'],
    derivation:
      "Baldwin 2011 prints ‘Fennel 0.25 25,000 96 287 60 3 12 12 26,136 26,136 300’ per 100 ft of row at 60 in between rows, 2.8 kg/m². The row is Fennel, at 12 in in the row and three rows a bed, read as bulb fennel. The figure is the table's yield per 100 ft bed, 287 lbs, at its bed spacing of 60 in. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 1.7 to 4 kg/m²",
  },
  shiso: {
    lowerKgPerM2: 2,
    upperKgPerM2: 3,
    tier: 'B',
    citations: ['prosea-perilla-frutescens'],
    derivation:
      'de Guzman et al. n.d. prints ‘Yields of fresh perilla leaves may reach 20-30 t/ha, or 2-3 t/ha dry weight.’ in metric tons per hectare, 2 kg/m². Fresh leaves. de Guzman et al. n.d. prints ‘Yields of fresh perilla leaves may reach 20-30 t/ha, or 2-3 t/ha dry weight.’ in metric tons per hectare, 3 kg/m². Fresh leaves, the high end of the same range. The band runs from the lowest of the 2 figures to the highest, 2 to 3 kg/m²',
  },
  'summer-savory': {
    lowerKgPerM2: 0.531,
    upperKgPerM2: 1.269,
    tier: 'B',
    citations: ['ziombra2008-summer-savory-sowing-harvest'],
    derivation:
      "Ziombra et al. 2008 prints ‘It is a Polish cultivar with the average of fresh herbage yield 9 t/ha’ in metric tons per hectare, 0.9 kg/m². Fresh herb of the 'Saturn' cultivar the trial grew, a figure the paper credits to Seidler-Łośykowska and Kaźmierczak 2005. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.53 to 1.3 kg/m²",
  },
  epazote: {
    lowerKgPerM2: 0.6608,
    upperKgPerM2: 1.579,
    tier: 'B',
    citations: ['pvamu-fact-sheet-epazote'],
    derivation:
      "Ampim et al. n.d. prints ‘It can produce 60 g. (2 oz.) per plant with a yield potential of 11.2 ton/ha (4.5 ton/A).’ in metric tons per hectare, 1.1 kg/m². Leaves. The sheet's 4.5 ton/A is the same yield in metric tons per acre, so its ton is the metric ton. Its 60 g a plant at its own 200 plants/m2 would be ten times as much, so the per-area figure is the one taken. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.66 to 1.6 kg/m²",
  },
  catnip: {
    lowerKgPerM2: 0.44,
    upperKgPerM2: 0.67,
    tier: 'B',
    basis: 'dried leaf',
    citations: ['ferguson-1990-catnip-north-carolina'],
    derivation:
      'Ferguson et al. 1990 prints ‘Yields of 4.4 to 6.7 tonnes/ha dry weight can be expected in years when growing conditions are good.’ in metric tons per hectare, 0.44 kg/m². Dry weight, in North Carolina in years when growing conditions are good. Ferguson et al. 1990 prints ‘Yields of 4.4 to 6.7 tonnes/ha dry weight can be expected in years when growing conditions are good.’ in metric tons per hectare, 0.67 kg/m². Dry weight, the high end of the same range. The band runs from the lowest of the 2 figures to the highest, 0.44 to 0.67 kg/m²',
  },
  strawberry: {
    lowerKgPerM2: 2.371,
    upperKgPerM2: 5.92,
    tier: 'B',
    citations: ['fontenot2007-lsu-garden-yields', 'usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'Fontenot et al. 2007 prints ‘Strawberries: 170 lbs.’ per 100 ft of row at 36 in between rows, 2.8 kg/m². The page puts rows at least 36 to 42 inches apart. Fontenot et al. 2007 prints ‘Strawberries: 170 lbs.’ per 100 ft of row at 42 in between rows, 2.4 kg/m². USDA National Agricultural Statistics Service 2025 prints ‘Strawberry [...] 56,300 56,800 61,200 25.35 25.30 26.41’ in short tons per acre, 5.9 kg/m². The 2024 figure, the last of the three yields printed. The band runs from the lowest of the 3 figures to the highest, 2.4 to 5.9 kg/m²',
  },
  raspberry: {
    lowerKgPerM2: 0.7129,
    upperKgPerM2: 1.704,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Raspberry [...] 15,700 14,800 16,800 5.13 4.67 5.39’ in short tons per acre, 1.2 kg/m². The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.71 to 1.7 kg/m²',
  },
  blueberry: {
    lowerKgPerM2: 0.5013,
    upperKgPerM2: 1.198,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Blueberry, Cultivated [...] 104,900 102,400 104,800 3.24 3.17 3.79’ in short tons per acre, 0.85 kg/m². The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.5 to 1.2 kg/m²',
  },
  'lowbush-blueberry': {
    lowerKgPerM2: 0.3148,
    upperKgPerM2: 0.7523,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Blueberry, Wild (Maine) [...] 24,300 22,500 19,100 1.97 1.84 2.38’ in short tons per acre, 0.53 kg/m². The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.31 to 0.75 kg/m²',
  },
  cranberry: {
    lowerKgPerM2: 1.599,
    upperKgPerM2: 3.821,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Cranberry [...] 36,500 35,700 37,000 11.01 11.36 12.09’ in short tons per acre, 2.7 kg/m². The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 1.6 to 3.8 kg/m²',
  },
  rhubarb: {
    lowerKgPerM2: 1.172,
    upperKgPerM2: 1.465,
    tier: 'B',
    citations: ['jauron2013-isu-pm819-home-garden'],
    derivation:
      'Jauron 2013 prints ‘Rhubarb 3 crowns 1, 2, 3 24–36 48–60 2 year 12 lb.’ per 10 ft of row at 48 in between rows, 1.5 kg/m². Jauron 2013 prints ‘Rhubarb 3 crowns 1, 2, 3 24–36 48–60 2 year 12 lb.’ per 10 ft of row at 60 in between rows, 1.2 kg/m². The band runs from the lowest of the 2 figures to the highest, 1.2 to 1.5 kg/m²',
  },
  asparagus: {
    lowerKgPerM2: 0.3662,
    upperKgPerM2: 0.4882,
    tier: 'B',
    citations: [
      'jadrnicek2025-vce-426-331-planting-guide',
      'upham2023-ksu-mf315-planting-guide',
      'jauron2013-isu-pm819-home-garden',
    ],
    derivation:
      "Jadrnicek et al. 2025 prints ‘Asparagus 12-18 in 36-48 in 10 crowns 3-4 lbs’ per 10 ft of row at 36 in between rows, 0.49 kg/m². Read as the low yield at the narrow row spacing. Jadrnicek et al. 2025 prints ‘Asparagus 12-18 in 36-48 in 10 crowns 3-4 lbs’ per 10 ft of row at 48 in between rows, 0.49 kg/m². Read as the high yield at the wide row spacing. Upham et al. 2023 prints ‘Asparagus 3 lb.’ per 10 ft of row at 48 in between rows, 0.37 kg/m². The between-row spacing is from the guide's Vegetable Crop Information table, p. 3. Jauron 2013 prints ‘Asparagus 7 crowns 1, 2, 3 12–18 36–48 2 years 3–4 lb.’ per 10 ft of row at 36 in between rows, 0.49 kg/m². Read as the low yield at the narrow row spacing. Jauron 2013 prints ‘Asparagus 7 crowns 1, 2, 3 12–18 36–48 2 years 3–4 lb.’ per 10 ft of row at 48 in between rows, 0.49 kg/m². Read as the high yield at the wide row spacing. The band runs from the lowest of the 5 figures to the highest, 0.37 to 0.49 kg/m²",
  },
  'globe-artichoke': {
    lowerKgPerM2: 1.058,
    upperKgPerM2: 2.529,
    tier: 'A',
    citations: ['usda-nass-2025-vegetables-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Artichokes for Fresh Market and Processing [...] United States [...] 155.0 180.0 160.0 759.5 774.0 672.0’ in hundredweight per acre, 1.8 kg/m². The 2024 figure, the third of the three years printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 1.1 to 2.5 kg/m²',
  },
  grape: {
    lowerKgPerM2: 0.7737,
    upperKgPerM2: 1.849,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Grape [...] 899,000 891,000 923,000 6.63 6.62 5.85’ in short tons per acre, 1.3 kg/m². The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.77 to 1.8 kg/m²',
  },
  apple: {
    lowerKgPerM2: 2.397,
    upperKgPerM2: 5.727,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Apple, commercial [...] 302,300 300,000 299,500 16.50 19.12 18.12’ in short tons per acre, 4.1 kg/m². The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 2.4 to 5.7 kg/m²',
  },
  pear: {
    lowerKgPerM2: 1.653,
    upperKgPerM2: 3.951,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Pear [...] 40,700 40,300 41,000 15.90 17.20 12.50’ in short tons per acre, 2.8 kg/m². The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 1.7 to 4 kg/m²',
  },
  peach: {
    lowerKgPerM2: 1.692,
    upperKgPerM2: 2.154,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Nectarine (California) [...] 16,300 16,100 17,000 8.40 9.05 7.55’ in short tons per acre, 1.7 kg/m². NASS surveys nectarines apart from peaches. The catalog has one crop for both. The 2024 figure, the last of the three yields printed. USDA National Agricultural Statistics Service 2025 prints ‘Peach [...] 76,100 73,800 73,800 8.50 7.99 9.61’ in short tons per acre, 2.2 kg/m². The 2024 figure, the last of the three yields printed. The band runs from the lowest of the 2 figures to the highest, 1.7 to 2.2 kg/m²',
  },
  almond: {
    lowerKgPerM2: 0.2116,
    upperKgPerM2: 0.5057,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Almond (California) 1 [...] 1,350,000 1,380,000 1,380,000 1.53 1.40 1.60’ in short tons per acre, 0.36 kg/m². Tree nuts are in tons in-shell equivalent. The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.21 to 0.51 kg/m²',
  },
  pistachio: {
    lowerKgPerM2: 0.1481,
    upperKgPerM2: 0.354,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Pistachio (California) [...] 428,000 462,000 489,000 1.03 1.61 1.12’ in short tons per acre, 0.25 kg/m². Tree nuts are in tons in-shell equivalent. The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.15 to 0.35 kg/m²',
  },
  plum: {
    lowerKgPerM2: 1.419,
    upperKgPerM2: 2.132,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Plum (California) [...] 10,100 9,800 9,600 7.01 9.14 9.51’ in short tons per acre, 2.1 kg/m². The 2024 figure, the last of the three yields printed. USDA National Agricultural Statistics Service 2025 prints ‘Prune (California) [...] 37,000 36,000 37,000 5.67 7.41 6.33’ in short tons per acre, 1.4 kg/m². Prunes are dried plums. The row is in tons fresh equivalent. The 2024 figure, the last of the three yields printed. The band runs from the lowest of the 2 figures to the highest, 1.4 to 2.1 kg/m²',
  },
  'cherry-sweet': {
    lowerKgPerM2: 0.5079,
    upperKgPerM2: 1.214,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Cherry, Sweet [...] 86,500 88,000 95,600 2.58 4.03 3.84’ in short tons per acre, 0.86 kg/m². The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.51 to 1.2 kg/m²',
  },
  'cherry-sour': {
    lowerKgPerM2: 0.492,
    upperKgPerM2: 1.176,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Cherry, Tart [...] 34,600 33,700 28,900 3.49 2.93 3.72’ in short tons per acre, 0.83 kg/m². The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.49 to 1.2 kg/m²',
  },
  apricot: {
    lowerKgPerM2: 0.7896,
    upperKgPerM2: 1.887,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Apricot [...] 6,290 5,940 5,750 4.62 6.03 5.97’ in short tons per acre, 1.3 kg/m². The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.79 to 1.9 kg/m²',
  },
  fig: {
    lowerKgPerM2: 0.6244,
    upperKgPerM2: 1.492,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","569","\'01315","Figs","5412","Yield","2024","2024","kg/ha","10582.400000","E",’ in kilograms per hectare, 1.1 kg/m². FAOSTAT flags the 2024 figure E, \'Estimated value\'. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.62 to 1.5 kg/m²',
  },
  hazelnut: {
    lowerKgPerM2: 0.1455,
    upperKgPerM2: 0.3477,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Hazelnut (Oregon) [...] 68,000 76,000 88,000 1.14 1.24 1.10’ in short tons per acre, 0.25 kg/m². Tree nuts are in tons in-shell equivalent. The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.15 to 0.35 kg/m²',
  },
  walnut: {
    lowerKgPerM2: 0.2156,
    upperKgPerM2: 0.5152,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Walnut (California) [...] 400,000 385,000 370,000 1.89 2.15 1.63’ in short tons per acre, 0.37 kg/m². Tree nuts are in tons in-shell equivalent. The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.22 to 0.52 kg/m²',
  },
  pecan: {
    lowerKgPerM2: 0.03968,
    upperKgPerM2: 0.09482,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Pecan [...] 442,000 436,000 442,100 0.33 0.35 0.30’ in short tons per acre, 0.067 kg/m². Tree nuts are in tons in-shell equivalent. The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.04 to 0.095 kg/m²',
  },
  kiwifruit: {
    lowerKgPerM2: 0.8994,
    upperKgPerM2: 2.149,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Kiwifruit (California) [...] 4,800 5,000 5,200 7.50 5.50 6.80’ in short tons per acre, 1.5 kg/m². The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.9 to 2.1 kg/m²',
  },
  hops: {
    lowerKgPerM2: 0.1285,
    upperKgPerM2: 0.3072,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","677","\'01659","Hop cones","5412","Yield","2024","2024","kg/ha","2178.700000","A",’ in kilograms per hectare, 0.22 kg/m². With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.13 to 0.31 kg/m²',
  },
  taro: {
    lowerKgPerM2: 0.6608,
    upperKgPerM2: 1.579,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","136","\'01550","Taro","5412","Yield","2024","2024","kg/ha","11200.200000","E",’ in kilograms per hectare, 1.1 kg/m². FAOSTAT flags the 2024 figure E, \'Estimated value\'. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.66 to 1.6 kg/m²',
  },
  sugarcane: {
    lowerKgPerM2: 4.968,
    upperKgPerM2: 11.87,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","156","\'01802","Sugar cane","5412","Yield","2024","2024","kg/ha","84205.600000","A",’ in kilograms per hectare, 8.4 kg/m². With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 5 to 12 kg/m²',
  },
  lemon: {
    lowerKgPerM2: 2.409,
    upperKgPerM2: 5.758,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","497","\'01322","Lemons and limes","5412","Yield","2024","2024","kg/ha","40837.800000","A",’ in kilograms per hectare, 4.1 kg/m². One item, Lemons and limes, covers both crops. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 2.4 to 5.8 kg/m²',
  },
  orange: {
    lowerKgPerM2: 0.9803,
    upperKgPerM2: 2.343,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","490","\'01323","Oranges","5412","Yield","2024","2024","kg/ha","16615.300000","A",’ in kilograms per hectare, 1.7 kg/m². With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.98 to 2.3 kg/m²',
  },
  grapefruit: {
    lowerKgPerM2: 1.537,
    upperKgPerM2: 3.673,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","507","\'01321","Pomelos and grapefruits","5412","Yield","2024","2024","kg/ha","26051.400000","A",’ in kilograms per hectare, 2.6 kg/m². With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 1.5 to 3.7 kg/m²',
  },
  lime: {
    lowerKgPerM2: 2.409,
    upperKgPerM2: 5.758,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","497","\'01322","Lemons and limes","5412","Yield","2024","2024","kg/ha","40837.800000","A",’ in kilograms per hectare, 4.1 kg/m². One item, Lemons and limes, covers both crops. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 2.4 to 5.8 kg/m²',
  },
  mandarin: {
    lowerKgPerM2: 1.978,
    upperKgPerM2: 4.726,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","495","\'01324","Tangerines, mandarins, clementines","5412","Yield","2024","2024","kg/ha","33520.700000","A",’ in kilograms per hectare, 3.4 kg/m². With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 2 to 4.7 kg/m²',
  },
  mango: {
    lowerKgPerM2: 1.152,
    upperKgPerM2: 2.754,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","571","\'01316","Mangoes, guavas and mangosteens","5412","Yield","2024","2024","kg/ha","19531.800000","E",’ in kilograms per hectare, 2 kg/m². One item, Mangoes, guavas and mangosteens, covers both crops. FAOSTAT flags the 2024 figure E, \'Estimated value\'. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 1.2 to 2.8 kg/m²',
  },
  guava: {
    lowerKgPerM2: 1.152,
    upperKgPerM2: 2.754,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","571","\'01316","Mangoes, guavas and mangosteens","5412","Yield","2024","2024","kg/ha","19531.800000","E",’ in kilograms per hectare, 2 kg/m². One item, Mangoes, guavas and mangosteens, covers both crops. FAOSTAT flags the 2024 figure E, \'Estimated value\'. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 1.2 to 2.8 kg/m²',
  },
  papaya: {
    lowerKgPerM2: 1.136,
    upperKgPerM2: 2.715,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Papaya (Hawaii) [...] 700 650 640 8.36 7.88 8.59’ in short tons per acre, 1.9 kg/m². The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 1.1 to 2.7 kg/m²',
  },
  'sorghum-grain': {
    lowerKgPerM2: 0.2272,
    upperKgPerM2: 0.5429,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","83","\'0114","Sorghum","5412","Yield","2024","2024","kg/ha","3850.600000","A",’ in kilograms per hectare, 0.39 kg/m². With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.23 to 0.54 kg/m²',
  },
  olive: {
    lowerKgPerM2: 0.4999,
    upperKgPerM2: 1.195,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Olive (California) [...] 42,000 40,000 43,000 2.05 3.04 3.78’ in short tons per acre, 0.85 kg/m². The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.5 to 1.2 kg/m²',
  },
  avocado: {
    lowerKgPerM2: 0.492,
    upperKgPerM2: 1.176,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Avocado [...] 51,730 52,180 53,010 3.03 2.47 3.72’ in short tons per acre, 0.83 kg/m². The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.49 to 1.2 kg/m²',
  },
  macadamia: {
    lowerKgPerM2: 0.1442,
    upperKgPerM2: 0.3445,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Macadamia (Hawaii) [...] 16,200 16,000 16,400 1.16 1.15 1.09’ in short tons per acre, 0.24 kg/m². Tree nuts are in tons in-shell equivalent. The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.14 to 0.34 kg/m²',
  },
  coffee: {
    lowerKgPerM2: 0.2394,
    upperKgPerM2: 0.5721,
    tier: 'A',
    citations: ['usda-nass-2025-noncitrus-2024-summary'],
    derivation:
      'USDA National Agricultural Statistics Service 2025 prints ‘Coffee (Hawaii) [...] 7,500 7,400 7,000 1.58 1.58 1.81’ in short tons per acre, 0.41 kg/m². Hawaii coffee, on a cherry basis: the fruit as picked. The 2024 figure, the last of the three yields printed. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.24 to 0.57 kg/m²',
  },
  banana: {
    lowerKgPerM2: 0.6289,
    upperKgPerM2: 1.503,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","486","\'01312","Bananas","5412","Yield","2024","2024","kg/ha","10658.700000","E",’ in kilograms per hectare, 1.1 kg/m². FAOSTAT flags the 2024 figure E, \'Estimated value\'. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.63 to 1.5 kg/m²',
  },
  pineapple: {
    lowerKgPerM2: 1.739,
    upperKgPerM2: 4.156,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","574","\'01318","Pineapples","5412","Yield","2024","2024","kg/ha","29473.400000","E",’ in kilograms per hectare, 2.9 kg/m². FAOSTAT flags the 2024 figure E, \'Estimated value\'. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 1.7 to 4.2 kg/m²',
  },
  sunflower: {
    lowerKgPerM2: 0.1104,
    upperKgPerM2: 0.2639,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","267","\'01445","Sunflower seed","5412","Yield","2024","2024","kg/ha","1871.500000","A",’ in kilograms per hectare, 0.19 kg/m². With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.11 to 0.26 kg/m²',
  },
  buckwheat: {
    lowerKgPerM2: 0.0625,
    upperKgPerM2: 0.1494,
    tier: 'A',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","89","\'01192","Buckwheat","5412","Yield","2024","2024","kg/ha","1059.300000","E",’ in kilograms per hectare, 0.11 kg/m². FAOSTAT flags the 2024 figure E, \'Estimated value\'. With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.062 to 0.15 kg/m²',
  },
  'field-pea': {
    lowerKgPerM2: 0.1174,
    upperKgPerM2: 0.2804,
    tier: 'A',
    basis: 'seed',
    citations: ['faostat-2025-qcl-crop-production'],
    derivation:
      'FAO 2025 prints ‘"231","\'840","United States of America","187","\'01705","Peas, dry","5412","Yield","2024","2024","kg/ha","1989.000000","A",’ in kilograms per hectare, 0.2 kg/m². With one figure, the band is that figure plus or minus 41%, this app’s own allowance: the median half-width over the midpoint of the 62 crops with two or more figures, 0.12 to 0.28 kg/m²',
  },
}

/**
 * The one-figure allowance: a crop with one figure takes a band of that figure plus or minus this
 * share, the median half-width over the midpoint among the crops with two or more figures. This
 * app's own figure with no source, which the provenance ledger lists. Null while no crop has two
 */
export const FULL_SUN_YIELD_ONE_FIGURE_ALLOWANCE: number | null = 0.41
