# Equipment for every sport

## Purpose

Behavioral and structural decision: bikes (ADR 0002) become equipment,
which any sport can have, with several items per activity, so activities
can be found by their equipment, or by its lack.

## Decision

- **Equipment is bikes generalised.** The `bike` and `bike_rule` tables
  become `equipment` and `equipment_rule` (migration 049), and the Rust
  types, commands and UI are renamed to match (`Equipment`,
  `list_equipment`, `set_activity_equipment`, Settings → Equipment).
- **An item belongs to a built-in sport and a category** (migration
  050): free text such as `bike`, `shoes`, `skis`, `boots`, with
  suggestions per sport. Own sports use the equipment of the built-in
  sport they count as, as their activities are stored with it. Existing
  bikes are sport `bike`, category `bike`.
- **An activity holds one item per category**, in
  `activity_equipment (activity_id, category)` slots that record when and
  by what each was set (`user`, `rule`, `link`). A cleared slot is kept
  with no item, as `bike_set_at` was, so the link knows the rider chose
  none. `Activity.equipment_ids` lists the items held. One per category
  keeps the model simple (a ski has skis, boots and poles; a ride, one
  bike) while allowing several items.
- **Rules are settled per category**: the strongest unique claim among an
  activity's sport's items of a category fills that slot if empty.
- **The bike maintenance link sees only bikes**: items of sport `bike` and
  category `bike`, and activities' `bike` slots. Its wire format, tables
  (`bike_link_*`) and commands (`bike_link_*`, `bike_conflicts`, …) keep
  their names.
- **Finding activities by equipment** is client-side, like segments and
  streams: expression fields `equipment`, `equipment_categories`,
  `equipment_sports` and `bike`, and an Equipment filter (an item, a
  category missing on a sport's activities, or another sport's
  equipment).
- **Showing equipment in the activity list** is an option, off by
  default (`activity_list_equipment`), to keep rows uncluttered.

## Consequences

- `activity.bike_id`, `bike_set_at` and `bike_set_by` stay, cleared and
  unused: SQLite cannot drop a column a foreign key uses without
  rebuilding the activity table.
- Changing an item's category moves its slots, and is refused while an
  activity holding it already has another item of the new category.
- `bindings.ts` is patched by hand from the `ipc_types` export until
  `just bindings` runs on a Mac.
