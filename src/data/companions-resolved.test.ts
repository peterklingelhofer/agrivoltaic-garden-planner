import { readFileSync } from 'node:fs'
import { isDeepStrictEqual } from 'node:util'
import { describe, expect, it } from 'bun:test'
import { FUNCTIONAL_GROUPS, loadCompanionRules, loadRotationConstraints } from './companions'

type Entry = Record<string, unknown>

/**
 * That `data/companions.resolved.json` still says what `loadCompanionRules` and
 * `loadRotationConstraints` return.
 *
 * `bun run generate` writes that file and CI diffs it, which catches a rule edited without
 * regenerating. This catches the other direction: a generator that stops copying a field. The CI
 * check would accept a generator that dropped `scope`, because the committed file and a fresh one
 * would agree with each other and disagree with the rules.
 *
 * Written against the file on disk, because the file is what the Rust crate reads
 */
const RESOLVED = JSON.parse(readFileSync('data/companions.resolved.json', 'utf8')) as {
  format: string
  generatedFrom: string
  rules: readonly Entry[]
  rotation: readonly Entry[]
  functionalGroups: Record<string, readonly string[]>
}

const RULES = await loadCompanionRules()
const ROTATION = await loadRotationConstraints()

/** The ids of the entries whose written form differs from what JSON keeps of the loaded entry */
const staleIds = (
  loaded: readonly { readonly id: string }[],
  written: readonly unknown[],
): string[] =>
  loaded
    .filter((entry, index) => !isDeepStrictEqual(JSON.parse(JSON.stringify(entry)), written[index]))
    .map((entry) => entry.id)

const without = (entry: Entry, field: string): Entry =>
  Object.fromEntries(Object.entries(entry).filter(([key]) => key !== field))

describe('the resolved companion rules and rotation constraints', () => {
  it('declares a format and where it came from', () => {
    expect(RESOLVED.format).toBe('agv-companions-resolved/1')
    expect(RESOLVED.generatedFrom).toBe('src/data/companions.ts')
  })

  it('has every rule, once, in the authored order', () => {
    const ids = RESOLVED.rules.map((rule) => rule.id)
    expect(ids).toEqual(RULES.map((rule) => rule.id))
    expect(new Set(ids).size).toBe(ids.length)
  })

  it('carries the functional-group table the endpoint matcher reads', () => {
    expect(RESOLVED.functionalGroups).toEqual(FUNCTIONAL_GROUPS)
  })

  it('has every rotation constraint, once, in the authored order', () => {
    const ids = RESOLVED.rotation.map((constraint) => constraint.id)
    expect(ids).toEqual(ROTATION.map((constraint) => constraint.id))
    expect(new Set(ids).size).toBe(ids.length)
  })

  /**
   * Every field of every entry. A rule is a record with records inside it, and the one that
   * drifts will be the one nobody sampled
   */
  it('matches the loaded rules and rotation constraints entry for entry', () => {
    expect(staleIds(RULES, RESOLVED.rules), 'run `bun run generate`').toEqual([])
    expect(staleIds(ROTATION, RESOLVED.rotation), 'run `bun run generate`').toEqual([])
  })

  /**
   * Non-vacuity: the comparison above must be able to fail. An entry compared with itself would
   * pass whatever the generator did with it
   */
  it('would notice a changed or dropped field', () => {
    const rule = RESOLVED.rules[0] as Entry
    const otherRules = RESOLVED.rules.slice(1)
    const changedRule = { ...rule, valence: rule.valence === 0 ? 1 : 0 }
    expect(staleIds(RULES, [changedRule, ...otherRules])).toEqual([RULES[0]?.id])
    expect(staleIds(RULES, [without(rule, 'scope'), ...otherRules])).toEqual([RULES[0]?.id])

    const constraint = RESOLVED.rotation[0] as Entry
    const otherConstraints = RESOLVED.rotation.slice(1)
    const changedConstraint = { ...constraint, rotationEffective: !constraint.rotationEffective }
    expect(staleIds(ROTATION, [changedConstraint, ...otherConstraints])).toEqual([ROTATION[0]?.id])
    expect(staleIds(ROTATION, [without(constraint, 'pathogen'), ...otherConstraints])).toEqual([
      ROTATION[0]?.id,
    ])
  })
})
