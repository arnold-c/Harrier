# Bikes, and a link with bike maintenance

## Purpose

Bikes have since become equipment for every sport (ADR 0003); the link
still sees only bikes and activities' bike slots.

Behavioral and structural decision: let Harrier keep a list of bikes,
assign rides to them by hand or by dated device and subsport rules,
and keep both in step with bike maintenance (`arnold-c/bikemaintenance`)
in either or both directions, with disagreements reviewed in context.

## Decision

- **Bikes are library data, not a UI setting.** Unlike own sports
  (the `sports` setting), bikes live in tables (`bike`, `bike_rule`),
  since the link and the import pipeline need them. They are edited in
  Settings → Bikes, which looks like Settings → Sports: name, type,
  purchase and retirement dates, and per bike its rules.
- **An activity names its bike** (`activity.bike_id`), with when and how
  it was set (`bike_set_at`, `bike_set_by`: `user`, `rule` or `link`).
  The bike counts as a user edit for merges (`edited_fields`).
- **Dated rules.** A rule gives a bike the rides of one recording
  device or sub-sport between two dates. New bike rides get a bike from
  the rules as they enter the library, and Settings → Bikes applies
  them to unassigned rides on request. A ride two bikes' rules claim is
  left for the rider.
- **No duplicate bikes**: a bike cannot be created or renamed to the
  name (ignoring case) of another whose start (purchase, else creation)
  is within 31 days.
- **Harrier is the link's client.** Settings → Bike maintenance takes
  the server's address and link token, the send, receive and batch
  settings, and an optional address for Harrier's own pages (so bike
  maintenance can link to a ride). A `BikeLink` job syncs once a minute
  while linked, and straight after a bike change unless sends are
  batched. The settings show both directions, Harrier's and bike
  maintenance's settings side by side, and which one stops a direction.
- **Bikes from bike maintenance arrive to review** (accept, merge into
  an existing bike, or dismiss); **ride conflicts** go to Bike review, a
  full-screen view like the import review: a list beside the whole
  activity, keeping Harrier's bike or bike maintenance's.
- **Asking first.** Bike maintenance's changes can be taken
  automatically, after approving each one, or not at all. While asking
  first, a change that would apply waits in Bike review as a proposal
  (Accept takes it and confirms it; Decline keeps both apps as they are),
  and bike maintenance holds the activity until it changes. Migration
  048 records which reviews are proposals and which bikes are held.
- **`?activity=<id>`** in a server page's address opens that activity,
  so bike maintenance's review can link to it.

The protocol, matching and conflict rules are bike maintenance's ADR
0002 (`docs/adr/0002-harrier-link.md` there), its reference.

## Consequences

- The link token is kept in the library's settings, like other
  settings, so backups carry it; `HARRIER_BIKEMAINTENANCE_TOKEN`
  overrides it for those who keep it in a password manager.
- Deleting a bike unassigns its rides here and is remembered so the
  link does not bring it back; bike maintenance keeps its copy.
- `bindings.ts` is patched by hand from the `ipc_types` export until
  `just bindings` runs on a Mac.
