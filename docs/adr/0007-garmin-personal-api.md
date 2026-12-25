# Garmin Connect through the official Personal API

## Purpose

Records a behavioural decision already in place: Harrier fetches
activities from Garmin Connect with a Personal API key the user creates,
rather than signing in as the Connect app does.

## Decision

- **The Personal API** (`personal.connectapi.garmin.com`;
  `harrier-garmin`). The user creates a key on Garmin Connect (it lasts
  30 days to a year, as they choose) and enters it in Settings or with
  `harrier garmin set-key`. Harrier exchanges it for day-long access
  tokens, renewing them before expiry and once on a refused token.
- **The key lives outside every library**, in
  `~/Library/Application Support/Harrier/`, readable only by the user.
  Backups never carry it and resetting a library keeps it. It was one
  `garmin_personal_api.json` for every library; since
  [0008](0008-athletes-per-client.md) each athlete has a key file of
  their own there (`garmin_personal_api-<id>.json`, named in the
  athlete's settings), and one who synced before took a copy of the
  shared one.
- **Or in a password manager**: as `$GARMIN_PERSONAL_API_KEY` (the
  variable Garmin's own client reads), or from a command Harrier runs
  (such as `op read …`). The command runs only when a new token is
  needed, about daily, so a manager asking for Touch ID asks rarely.
  Tokens are cached with a hash of their source, so a key from a manager
  is never written down.
- **harrier-server refuses to set a key command**, as a page could
  otherwise run programs on the server's computer. It can be set there
  with the CLI.
- **TLS is rustls with the system's trust store** on every platform. The
  host needs TLS 1.3, which macOS's native TLS (Secure Transport) does
  not offer, and the code tested on Linux is then the code that ships.

## Consequences

- Setting the key is an ordinary command, so it works from a server
  page; the sign-in window, its event and the server's refusal of it
  went away.
- Users must make a key on Garmin's site, and make a new one when it
  expires; an expired key is reported as refused.
- Only what the Personal API offers is available: the activity list,
  original files and the display name.

## Considered options

- **The Connect app's sign-in** (a port of python-garminconnect's ticket
  exchange and OAuth tokens), which Harrier used first: no key to make,
  but unofficial, so it can break whenever Garmin changes the sign-in,
  and it needed a sign-in window only the desktop app could show.
- **Native TLS on macOS**: fails on the Personal API host with
  "bad protocol version", as it stops at TLS 1.2.
