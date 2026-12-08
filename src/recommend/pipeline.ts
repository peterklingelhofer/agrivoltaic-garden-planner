import {
  type RecommendationPipelineInput,
  rustRecommendConstants,
  rustRunRecommendationPipeline,
} from '../sim/rust-agro'
import type { RecommendationSet } from '../types/recommend'

/**
 * The recommendation pipeline, Decision Record 10's stages 1 to 6, is
 * `run_recommendation_pipeline` in `crates/agv-agro/src/recommend/pipeline.rs`, tested in
 * `crates/agv-agro/tests/recommend_spec.rs`. Stage 0 already ran in `src/data/site.ts#resolveSite`.
 * It reads the catalog, the companion rules and the rotation constraints the core was handed at
 * install, so a caller sends only the site, the plot, the beds' light and the options
 */
export type PipelineInput = RecommendationPipelineInput

/**
 * Every bed's ranking, each crop with the factor that limits it, `run_recommendation_pipeline`:
 * there are no silent drops
 */
export const runRecommendationPipeline = (input: PipelineInput): readonly RecommendationSet[] =>
  rustRunRecommendationPipeline(input)

/** The year of growth the ranking reads a crop's mature size at (`DEFAULT_TARGET_YEAR`) */
export const defaultTargetYear = (): number => rustRecommendConstants().defaultTargetYear
