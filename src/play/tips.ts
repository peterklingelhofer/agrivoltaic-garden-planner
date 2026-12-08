import type { GameView } from '../sim/rust-game'
import type { BedId } from '../types/ids'
import type { HoverLabel } from '../ui/hover'

/**
 * The tip over a bed in the scene, as the planner's tooltip names a bed: the bed's label, and
 * under it the rules' words for its crop and its state, "tomato, thirsty" or "empty", the same
 * words as its row at the foot. The scene's beds are the game's own, `Garden::planner_plot`, so a
 * bed's id finds it. Null for a bed the view doesn't hold
 */
export const bedTip = (view: GameView, bedId: BedId): HoverLabel | null => {
  const index = view.beds.findIndex((bed) => bed.id === bedId)
  const bed = view.beds[index]
  const tip = view.lines.tips[index]
  return bed === undefined || tip === undefined ? null : { title: bed.label, detail: tip }
}
