// The bikes the app shows (see bikes.ts): reactive, so pickers follow
// changes made in Settings → Bikes and by the bike maintenance link.

import { api, inTauri } from "../api/client";
import type { Bike } from "../api/client";

export const bikes: { all: Bike[] } = $state({ all: [] });

export async function restoreBikes(): Promise<void> {
  if (inTauri()) bikes.all = await api.listBikes();
}

export function bikeName(id: number | null | undefined): string | null {
  if (id === null || id === undefined) return null;
  return bikes.all.find((b) => b.id === id)?.name ?? null;
}
