import {
  keptPerCore,
  type RuleEffect,
  rustRuleEffect,
  rustRulesApply,
  type ScopeContext,
} from '../../sim/rust-agro'
import type { CompanionRule, ScorableCompanionRule } from '../../types/companion'

/**
 * The companion and rotation stage is `crates/agv-agro/src/stages/interactions.rs`
 * (`interactions_stage`, `rule_effect`, `rule_applies_in_context`), tested in
 * `crates/agv-agro/tests/stages_spec.rs`. The pair engine reads two pieces of it here
 */
export type { RuleEffect, ScopeContext }

const keptRuleEffect = keptPerCore(rustRuleEffect)

/** The one place a scorable rule turns into numbers, `rule_effect`. Kept per rule record */
export const ruleEffect = (rule: ScorableCompanionRule): RuleEffect => keptRuleEffect(rule)

/**
 * For each context, whether each rule's scope admits it at this climate and scale,
 * `rule_applies_in_context` over every pair in one crossing: answer[context][rule]. A scope is a
 * filter, so a result from 1 ha corn plots in Kenya doesn't fire for a 2 square meter raised bed
 * in Ohio, and it reads no history, so the contexts carry none
 */
export const rulesApply = (
  rules: readonly CompanionRule[],
  contexts: readonly ScopeContext[],
  koppenCode: string,
  scale: 'bed' | 'plot' | 'field',
): readonly (readonly boolean[])[] => rustRulesApply(rules, contexts, koppenCode, scale)
