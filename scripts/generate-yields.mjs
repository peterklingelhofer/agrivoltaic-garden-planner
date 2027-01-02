/**
 * Emits `src/data/catalog/yields.generated.ts` from `docs/crop-yields.json`.
 *
 * The JSON is the provenance record: for each catalog crop it covers, every full-sun yield a cited
 * source prints, in the source's own words, with its unit and the spacing or plant density that
 * turns it into an area. This converts each figure to kg/m² and writes, keyed by crop id, the
 * lowest to the highest as the crop's band, the lowest tier among the sources, their citekeys and
 * a sentence per figure on where its number came from. The conversion happens here and nowhere
 * else, so the numbers `schema.ts` reads can't drift from the record that says where each one came
 * from.
 *
 * A figure that isn't the crop as picked says what it weighs in `basis`, `dried leaf` or `seed`,
 * and a crop's figures share one basis, which its row carries.
 *
 * A crop with one figure has no spread of its own. Its band is that figure plus or minus the median
 * half-width over the midpoint of the crops with two or more, rounded to a whole percent, which is
 * this app's own allowance: a design figure no source sets, printed in the output's header and in
 * each such crop's derivation. A sentence names each work as `citationMarker` in
 * `src/data/citations.ts` does, from the ledger, so a derivation and the Sources step agree.
 *
 * It refuses a record it can't read whole: an unknown unit, a per-row figure without its spacing, a
 * per-plant figure without its density, a crop id `data/crop-catalog.json` doesn't have, a citekey
 * the record's sources or the ledger lack, a basis it doesn't know, a crop with figures on two
 * bases, and one-figure crops with no crop of two or more to widen them by.
 *
 * The output is formatted the way Biome formats it, so `bun run generate` leaves a clean tree
 * and `biome check` has nothing to say about a file it didn't write.
 *
 *     node scripts/generate-yields.mjs
 *     node scripts/generate-yields.mjs --record <json> --out <ts>   # another record, as the test runs it
 */
import { readFileSync, writeFileSync } from 'node:fs'
import { parseArgs } from 'node:util'

const ROOT = new URL('..', import.meta.url)

const { values: flags } = parseArgs({
  options: { record: { type: 'string' }, out: { type: 'string' } },
})
const RECORD = flags.record ?? 'docs/crop-yields.json'
const TARGET = flags.out ?? 'src/data/catalog/yields.generated.ts'

const read = (path) => JSON.parse(readFileSync(new URL(path, ROOT), 'utf8'))

const record = read(RECORD)
const catalogIds = read('data/crop-catalog.json').crops.map((crop) => crop.id)
const ledger = new Map(read('docs/CITATIONS.csl.json').map((entry) => [entry.id, entry]))

const refuse = (message) => {
  throw new Error(`${RECORD}: ${message}`)
}

if (record.format !== 'agv-crop-yields/1') {
  refuse(`format is ${JSON.stringify(record.format)}, and this reads agv-crop-yields/1`)
}

const POUND_KG = 0.45359237
const SQUARE_FOOT_M2 = 0.09290304
const SHORT_TON_KG = 907.18474
const HUNDREDWEIGHT_KG = 45.359237
const ACRE_M2 = 4046.8564224

const positive = (value) => typeof value === 'number' && Number.isFinite(value) && value > 0

/** Two significant figures, the most a round guidance figure supports in a sentence */
const said = (value) => String(Number(value.toPrecision(2)))

/** A count and the word for it, agreeing: "1 crop", "52 crops" */
const plural = (count, one, many) => `${String(count)} ${count === 1 ? one : many}`

const perRow = (feet) => ({
  needs: (figure) => {
    if (!positive(figure.rowSpacingIn)) return 'a per-row figure needs rowSpacingIn'
    if (figure.rowSpacingBasis !== 'table' && figure.rowSpacingBasis !== 'catalog') {
      return 'a per-row figure needs rowSpacingBasis, table or catalog'
    }
    return null
  },
  kgPerM2: (figure) =>
    (figure.value * POUND_KG) / (feet * (figure.rowSpacingIn / 12) * SQUARE_FOOT_M2),
  // a spacing the table prints is quoted as printed, and the catalog's, converted from cm, is rounded
  phrase: (figure) =>
    figure.rowSpacingBasis === 'table'
      ? `per ${String(feet)} ft of row at ${String(figure.rowSpacingIn)} in between rows`
      : `per ${String(feet)} ft of row, read at the catalog’s ${said(figure.rowSpacingIn)} in between rows`,
})

const perArea = (kgPerM2, words) => ({
  needs: () => null,
  kgPerM2: (figure) => kgPerM2(figure.value),
  phrase: () => words,
})

/** Each unit the record's readme lists, with what it needs and how it becomes kg/m² */
const UNITS = {
  'lb per 1 ft row': perRow(1),
  'lb per 10 ft row': perRow(10),
  'lb per 100 ft row': perRow(100),
  'lb per plant': {
    needs: (figure) =>
      positive(figure.plantsPerM2) ? null : 'a per-plant figure needs plantsPerM2',
    kgPerM2: (figure) => figure.value * POUND_KG * figure.plantsPerM2,
    phrase: (figure) => `per plant, read at ${said(figure.plantsPerM2)} plants per m²`,
  },
  'lb per acre': perArea((value) => (value * POUND_KG) / ACRE_M2, 'in pounds per acre'),
  'tons per acre': perArea((value) => (value * SHORT_TON_KG) / ACRE_M2, 'in short tons per acre'),
  'cwt per acre': perArea(
    (value) => (value * HUNDREDWEIGHT_KG) / ACRE_M2,
    'in hundredweight per acre',
  ),
  // a metric ton a hectare is a thousand kilograms over ten thousand square meters
  't per ha': perArea((value) => (value * 1000) / 10000, 'in metric tons per hectare'),
  'kg per ha': perArea((value) => value / 10000, 'in kilograms per hectare'),
  'kg per m2': perArea((value) => value, 'in kilograms per square meter'),
}

const MARKER_CHARS = 30

/** The work as `citationMarker` names it inside a sentence: surname and year, or the title's head */
const markerOf = (entry) => {
  const issued = entry.issued?.['date-parts']?.[0]?.[0]
  const year = issued === undefined ? 'n.d.' : String(issued)
  const authors = (entry.author ?? []).map(
    (name) => name.literal ?? [name.family, name.given].filter(Boolean).join(', '),
  )
  const first = authors[0]
  if (first !== undefined) {
    return `${first.split(',')[0] ?? first}${authors.length > 1 ? ' et al.' : ''} ${year}`
  }
  const head = entry.title.split(':')[0] ?? entry.title
  if (head.length <= MARKER_CHARS) return `${head} ${year}`
  const words = head.slice(0, MARKER_CHARS).split(' ')
  return `${words.length > 1 ? words.slice(0, -1).join(' ') : words.join(' ')}... ${year}`
}

/** Text on one line, each run of whitespace one space */
const oneLine = (text) => String(text).replace(/\s+/g, ' ').trim()

/** A note as a sentence of its own, the way the derivation joins them */
const sentence = (text) => oneLine(text).replace(/\.$/, '')

/** The record's own entry, never one an object inherits, so "constructor" isn't a unit */
const own = (object, key) => (Object.hasOwn(object ?? {}, key) ? object[key] : undefined)

/** What a figure can weigh other than the crop as picked */
const BASES = ['dried leaf', 'seed']

const known = new Set(catalogIds)

/** Each crop's figures in kg/m², checked, with the sentence that says where each came from */
const converted = new Map(
  Object.entries(record.crops ?? {}).map(([id, crop]) => {
    if (!known.has(id)) refuse(`${id} isn't a crop id in data/crop-catalog.json`)
    const figures = crop?.figures ?? []
    if (!Array.isArray(figures) || figures.length === 0) refuse(`${id} has no figures`)
    const checked = figures.map((figure, index) => {
      const where = `${id}'s figure ${String(index + 1)}`
      const unit = own(UNITS, figure.unit)
      if (unit === undefined) {
        refuse(
          `${where} has unit ${JSON.stringify(figure.unit)}, which isn't one of ${Object.keys(UNITS).join(', ')}`,
        )
      }
      if (!positive(figure.value)) refuse(`${where} has no positive value`)
      const missing = unit.needs(figure)
      if (missing !== null) refuse(`${where}: ${missing}`)
      if (figure.basis !== undefined && !BASES.includes(figure.basis)) {
        refuse(
          `${where} has basis ${JSON.stringify(figure.basis)}, which isn't one of ${BASES.join(', ')}`,
        )
      }
      const source = own(record.sources, figure.citation)
      if (source === undefined) {
        refuse(`${where} cites ${JSON.stringify(figure.citation)}, which the sources don't list`)
      }
      if (source.tier !== 'A' && source.tier !== 'B') {
        refuse(
          `source ${figure.citation} has tier ${JSON.stringify(source.tier)}, and a yield is A or B`,
        )
      }
      const entry = ledger.get(figure.citation)
      if (entry === undefined) refuse(`${figure.citation} isn't in docs/CITATIONS.csl.json`)
      if (typeof figure.printed !== 'string' || figure.printed.trim() === '') {
        refuse(`${where} has no printed text`)
      }
      const kg = unit.kgPerM2(figure)
      const words = `${markerOf(entry)} prints ‘${oneLine(figure.printed)}’ ${unit.phrase(figure)}, ${said(kg)} kg/m²`
      return {
        kg,
        basis: figure.basis,
        tier: source.tier,
        citation: figure.citation,
        sentences: figure.note === undefined ? [words] : [words, sentence(figure.note)],
      }
    })
    return [id, { figures: checked, note: crop.note }]
  }),
)

/** Half-width over midpoint, the spread a band has relative to its own size */
const relativeHalfWidth = (lower, upper) => (upper - lower) / (upper + lower)

const spreads = [...converted.values()]
  .filter((crop) => crop.figures.length > 1)
  .map((crop) => {
    const kgs = crop.figures.map((figure) => figure.kg)
    return relativeHalfWidth(Math.min(...kgs), Math.max(...kgs))
  })
  .sort((a, b) => a - b)
const middle = Math.floor(spreads.length / 2)
const median =
  spreads.length === 0
    ? null
    : spreads.length % 2 === 1
      ? spreads[middle]
      : (spreads[middle - 1] + spreads[middle]) / 2
// a whole percent, so the sentence that states the allowance is the allowance applied
const widening = median === null ? null : Math.round(median * 100) / 100
const wideningSaid = widening === null ? '' : `${String(Math.round(widening * 100))}%`

/** Four significant figures, well inside what a round source figure carries */
const stored = (value) => Number(value.toPrecision(4))

const rows = catalogIds
  .filter((id) => converted.has(id))
  .map((id) => {
    const crop = converted.get(id)
    const kgs = crop.figures.map((figure) => figure.kg)
    let lower = Math.min(...kgs)
    let upper = Math.max(...kgs)
    let closing = `The band runs from the lowest of the ${String(kgs.length)} figures to the highest, ${said(lower)} to ${said(upper)} kg/m²`
    if (kgs.length === 1) {
      if (widening === null) {
        refuse(
          `${id} has one figure and no crop has two or more, so there's no median spread to widen it by`,
        )
      }
      lower *= 1 - widening
      upper *= 1 + widening
      closing = `With one figure, the band is that figure plus or minus ${wideningSaid}, this app’s own allowance: the median half-width over the midpoint of the ${plural(spreads.length, 'crop', 'crops')} with two or more figures, ${said(lower)} to ${said(upper)} kg/m²`
    }
    const citations = [...new Set(crop.figures.map((figure) => figure.citation))]
    const bases = [...new Set(crop.figures.map((figure) => figure.basis))]
    if (bases.length > 1) refuse(`${id} has figures on more than one basis`)
    return {
      id,
      basis: bases[0],
      lower: stored(lower),
      upper: stored(upper),
      tier: crop.figures.some((figure) => figure.tier === 'B') ? 'B' : 'A',
      citations,
      derivation: [
        ...crop.figures.flatMap((figure) => figure.sentences),
        ...(crop.note === undefined ? [] : [sentence(crop.note)]),
        closing,
      ].join('. '),
    }
  })

const LINE_WIDTH = 100

const key = (name) => (/^[A-Za-z_$][\w$]*$/.test(name) ? name : `'${name}'`)

/** A string as Biome writes it: single quotes unless the text holds more of them than doubles */
const literal = (text) => {
  const singles = text.split("'").length - 1
  const doubles = text.split('"').length - 1
  const quote = singles > doubles ? '"' : "'"
  const escaped = text.replaceAll('\\', '\\\\').replaceAll(quote, `\\${quote}`)
  return `${quote}${escaped}${quote}`
}

/** A property on one line where it fits, the value on the next where it doesn't */
const property = (name, value) => {
  const line = `    ${name}: ${value},`
  return line.length <= LINE_WIDTH ? line : `    ${name}:\n      ${value},`
}

/** An array of strings on one line where it fits, one element a line where it doesn't */
const stringArray = (name, values) => {
  const items = values.map(literal)
  const line = `    ${name}: [${items.join(', ')}],`
  if (line.length <= LINE_WIDTH) return line
  return [`    ${name}: [`, ...items.map((item) => `      ${item},`), '    ],'].join('\n')
}

const entries = rows.map((row) =>
  [
    `  ${key(row.id)}: {`,
    `    lowerKgPerM2: ${String(row.lower)},`,
    `    upperKgPerM2: ${String(row.upper)},`,
    `    tier: '${row.tier}',`,
    ...(row.basis === undefined ? [] : [`    basis: ${literal(row.basis)},`]),
    stringArray('citations', row.citations),
    property('derivation', literal(row.derivation)),
    '  },',
  ].join('\n'),
)

/** A paragraph as doc-comment lines inside the print width, a word at a time */
const docLines = (text) => {
  const lines = []
  let line = ' *'
  for (const word of text.split(' ')) {
    if (line !== ' *' && `${line} ${word}`.length > LINE_WIDTH) {
      lines.push(line)
      line = ' *'
    }
    line = `${line} ${word}`
  }
  lines.push(line)
  return lines.join('\n')
}

const singles = rows.length - spreads.length
const allowance =
  rows.length === 0
    ? 'The record holds no figure yet, so no crop carries a full-sun yield'
    : `Of these, ${plural(spreads.length, 'crop has', 'crops have')} two or more figures, and the median half-width over the midpoint among them is ${wideningSaid}. ${
        singles === 0
          ? 'No crop has one figure, and one would be that figure plus or minus as much'
          : `The ${plural(singles, 'crop', 'crops')} with one figure ${singles === 1 ? 'is' : 'are'} that figure plus or minus as much`
      }, which is this app’s own allowance: a design figure no source sets`

const body = `// GENERATED FILE. Do not edit by hand
// Source of truth: docs/crop-yields.json
// Written by scripts/generate-yields.mjs, which \`bun run generate\` runs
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
${docLines(`Every catalog crop the record covers, keyed by crop id, which \`expandRow\` reads. ${allowance}`)}
 */
export const FULL_SUN_YIELD: Readonly<Record<string, FullSunYieldRow>> = {${entries.length === 0 ? '' : `\n${entries.join('\n')}\n`}}

/**
 * The one-figure allowance: a crop with one figure takes a band of that figure plus or minus this
 * share, the median half-width over the midpoint among the crops with two or more figures. This
 * app's own figure with no source, which the provenance ledger lists. Null while no crop has two
 */
export const FULL_SUN_YIELD_ONE_FIGURE_ALLOWANCE: number | null = ${widening === null ? 'null' : String(widening)}
`

writeFileSync(new URL(TARGET, ROOT), body)
console.log(`wrote ${String(rows.length)} full-sun yields to ${TARGET}`)
