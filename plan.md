# Plan: bikes become equipment

Generalise bikes to equipment for every sport, with several items per
activity, and let the activity list find activities by their equipment
(including those with none).

## Decisions

- **Equipment belongs to a built-in sport.** Own sports use the
  equipment of the built-in sport they count as.
- **An item has a category** (free text with suggestions per sport,
  e.g. bike, shoes, skis, boots, poles). Existing bikes become sport
  `bike`, category `bike`. Its old `bike_type` becomes `equipment_type`.
- **Several items per activity, one per category**: an activity's
  equipment is a set of slots `(activity, category) → item`, so a ski
  can have skis, boots and poles, and a ride has one bike. A slot
  records when and by what it was set (`user`, `rule`, `link`), and a
  cleared slot is kept with no item, as `bike_id`/`bike_set_at` were.
- **Rules** (device or sub-sport between dates) claim activities of
  their item's sport, and are resolved per category: the strongest
  unique claim fills an empty slot.
- **The bike maintenance link only sees the `bike` slot** and items of
  sport `bike` and category `bike`. Its wire format and its tables
  (`bike_link_*`) are unchanged; Bike review stays as it is.
- **Rename throughout**: Rust types, tables, API commands and
  TypeScript (`Equipment`, `listEquipment`, `setActivityEquipment`, …).
  Link commands keep their `bike_*` names. `activity.bike_id`,
  `bike_set_at` and `bike_set_by` cannot be dropped (SQLite refuses to
  drop a foreign-key column), so they are left unused and cleared.

## Steps

1. [x] **Structural: rename bikes to equipment.** Core, store
   (migration 049 renames `bike` → `equipment`, `bike_rule` →
   `equipment_rule`), service, API commands, bindings and UI. No
   behaviour change.
2. [x] **Behavioural: equipment for every sport, several per activity.**
   Migration 050 adds `sport`, `category`, and `activity_equipment`
   slots (copied from `bike_id`). `Activity.equipment_ids`. Rules per
   sport and category; the link reads and writes the `bike` slot;
   merges and replacements carry slots. Activity header and Edit…
   pick an item per category for any sport with equipment.
3. [x] **Behavioural: find activities by equipment.** Expression fields
   `equipment` (item names), `equipment_categories`, `equipment_sports`
   and `bike`, with an `equipment(...)` helper; an Equipment dropdown in
   the filter drawer (an item, a category missing, another sport's).
4. [x] **Behavioural: Settings → Equipment.** A section per sport with
   equipment (Bike first, then alphabetical); adding asks for sport and
   category; Bike maintenance stays under Bike. An option there shows
   the equipment in activity list rows (off by default).
5. [x] **Docs.** `equipment.mdx` (was `bikes.mdx`), `filtering.mdx`,
   ADR 0003, NOTES.md for review on macOS (bindings patched by hand).
